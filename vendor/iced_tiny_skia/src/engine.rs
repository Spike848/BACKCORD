use crate::Primitive;
use crate::core::renderer::Quad;
use crate::core::{
    Background, Color, Gradient, Rectangle, Size, Transformation,
};
use crate::graphics::{Image, Text};
use crate::text;

#[derive(Debug)]
pub struct Engine {
    text_pipeline: text::Pipeline,
    /// BACKCORD port (patches 17, 18 and 28): shadows worked out lately, by
    /// their shape, each as its nine slices, in the colours drawn lately.
    shadows: Shadows,
    glows: Glows,
    /// BACKCORD port (patch 32): where `clipped` draws a part of the frame.
    scratch: Vec<u32>,

    #[cfg(feature = "image")]
    pub(crate) raster_pipeline: crate::raster::Pipeline,
    #[cfg(feature = "svg")]
    pub(crate) vector_pipeline: crate::vector::Pipeline,
}

impl Engine {
    pub fn new() -> Self {
        Self {
            text_pipeline: text::Pipeline::new(),
            shadows: Shadows::default(),
            glows: Glows::default(),
            scratch: Vec::new(),
            #[cfg(feature = "image")]
            raster_pipeline: crate::raster::Pipeline::new(),
            #[cfg(feature = "svg")]
            vector_pipeline: crate::vector::Pipeline::new(),
        }
    }

    pub fn draw_quad(
        &mut self,
        quad: &Quad,
        background: &Background,
        transformation: Transformation,
        pixels: &mut tiny_skia::PixmapMut<'_>,
        clip_bounds: Rectangle,
    ) {
        let physical_bounds = quad.bounds * transformation;

        // BACKCORD port: a quad with no area has no path to build (tiny-skia
        // can't close one), and nothing to draw.
        if !(physical_bounds.width > 0.0 && physical_bounds.height > 0.0) {
            return;
        }

        // BACKCORD port (patch 11): a quad whose shadow alone reaches into
        // the clip still draws (its shadow). Stock, it was skipped, and a
        // damaged region over only the shadow lost it.
        let reach = shadow_reach(quad).map_or(physical_bounds, |reach| reach * transformation);

        if !clip_bounds.intersects(&physical_bounds.union(&reach)) {
            return;
        }

        // BACKCORD port: a plain rectangle of one colour, as most panels and
        // backgrounds are, is filled as its part inside the clip: no clip
        // mask and no anti-aliased path, which cost several times more per
        // pixel (a window-sized background was masked for every damaged
        // region).
        if let Background::Color(color) = background
            && <[f32; 4]>::from(quad.border.radius) == [0.0; 4]
            && (quad.border.width == 0.0 || quad.border.color.a == 0.0)
            && quad.shadow.color.a == 0.0
        {
            // Patch 19: written in directly (`blit::fill`).
            if let Some(visible) = physical_bounds.intersection(&clip_bounds) {
                crate::blit::fill(
                    (
                        visible.x.round() as i32,
                        visible.y.round() as i32,
                        (visible.x + visible.width).round() as i32,
                        (visible.y + visible.height).round() as i32,
                    ),
                    into_color(*color),
                    false,
                    pixels,
                );
            }
            return;
        }

        // BACKCORD port: a linear gradient on whole pixels (the nameplates'
        // fades and tints) is filled directly, only inside the clip; see
        // `crate::blit::gradient`.
        if let Background::Gradient(Gradient::Linear(linear)) = background
            && (quad.border.width == 0.0 || quad.border.color.a == 0.0)
            && quad.shadow.color.a == 0.0
            && let Some((x, y, width, height)) = whole_pixels(physical_bounds, transformation.scale_factor())
        {
            let (start, end) = linear.angle.to_distance(&quad.bounds);
            let (start, end) = (start * transformation, end * transformation);
            let mut stops: Vec<(f32, [f32; 4])> = Vec::with_capacity(8);
            for stop in linear.stops.into_iter().flatten() {
                // Ascending, as tiny-skia makes them.
                let offset = stop.offset.clamp(0.0, 1.0).max(stops.last().map_or(0.0, |last| last.0));
                let color = stop.color;
                stops.push((offset, [color.b, color.g, color.r, color.a]));
            }
            let scale = transformation.scale_factor();
            crate::blit::gradient(
                x,
                y,
                width,
                height,
                clip_bounds,
                <[f32; 4]>::from(quad.border.radius).map(|radius| radius * scale),
                (start.x, start.y),
                (end.x, end.y),
                &stops,
                pixels,
            );
            return;
        }

        // Make sure the border radius is not larger than the bounds
        let border_width = quad
            .border
            .width
            .min(quad.bounds.width / 2.0)
            .min(quad.bounds.height / 2.0);

        let mut fill_border_radius = <[f32; 4]>::from(quad.border.radius);

        for radius in &mut fill_border_radius {
            *radius = (*radius)
                .min(quad.bounds.width / 2.0)
                .min(quad.bounds.height / 2.0);
        }

        let shadow = quad.shadow;

        // BACKCORD port (patch 11): the shadow is worked out and drawn only
        // inside the clip rectangle (the damaged region and the layer).
        // Stock, its whole rectangle was drawn with no clip for every
        // damaged region: a menu's or the picker's shadow, half-opaque
        // black under all of it, was laid again over what was already
        // drawn, darkening it, and every pixel of it worked out each time.
        // The quad's body, under an opaque fill, gets no shadow at all:
        // the fill covers it. Only the bands of the clip outside it are
        // worked out (a scrolled list in a raised panel damages the panel,
        // and working the shadow out under all of it every frame cost more
        // than drawing the list).
        let corner = fill_border_radius
            .iter()
            .fold(0.0f32, |most, radius| most.max(*radius))
            * transformation.scale_factor();
        let body = {
            let (left, top) = (
                (physical_bounds.x + corner).ceil(),
                (physical_bounds.y + corner).ceil(),
            );
            let (right, bottom) = (
                (physical_bounds.x + physical_bounds.width - corner).floor(),
                (physical_bounds.y + physical_bounds.height - corner).floor(),
            );
            // BACKCORD port (patch 18): an opaque gradient covers it too (a
            // themed profile's card).
            let opaque = match background {
                Background::Color(color) => color.a >= 1.0,
                Background::Gradient(Gradient::Linear(linear)) => linear
                    .stops
                    .iter()
                    .flatten()
                    .all(|stop| stop.color.a >= 1.0),
            };
            (opaque
                && right > left
                && bottom > top)
                .then(|| Rectangle {
                    x: left,
                    y: top,
                    width: right - left,
                    height: bottom - top,
                })
        };
        if shadow.color.a > 0.0
            && let Some(visible) = reach.intersection(&clip_bounds)
        {
            // Whole pixels inside the clip, as the blit takes them: none
            // spills onto a neighbouring region already drawn.
            let (left, top) =
                (visible.x.round().max(0.0), visible.y.round().max(0.0));
            let visible = Rectangle {
                x: left,
                y: top,
                width: (visible.x + visible.width).round() - left,
                height: (visible.y + visible.height).round() - top,
            };
            let mut bands = Vec::with_capacity(4);
            match body.and_then(|body| body.intersection(&visible)) {
                Some(inner) => {
                    let (right, bottom) =
                        (visible.x + visible.width, visible.y + visible.height);
                    let (inner_right, inner_bottom) =
                        (inner.x + inner.width, inner.y + inner.height);
                    bands.extend([
                        Rectangle { x: visible.x, y: visible.y, width: visible.width, height: inner.y - visible.y },
                        Rectangle { x: visible.x, y: inner_bottom, width: visible.width, height: bottom - inner_bottom },
                        Rectangle { x: visible.x, y: inner.y, width: inner.x - visible.x, height: inner.height },
                        Rectangle { x: inner_right, y: inner.y, width: right - inner_right, height: inner.height },
                    ]);
                }
                None => bands.push(visible),
            }
            // BACKCORD port (patch 28): a shadow no pixel of which shows (a
            // region inside the quad's body) isn't worked out.
            bands.retain(|band| band.width >= 1.0 && band.height >= 1.0);

            let radii = fill_border_radius
                .into_iter()
                .map(|radius| radius * transformation.scale_factor())
                .collect::<Vec<_>>();
            // BACKCORD port (patch 17): a shadow is worked out once, kept by
            // its shape (size, place within a pixel, corners, blur, offset,
            // colour), and each band is a copy from it. The hover bar
            // moving with a scroll had every pixel of its shadow worked out
            // again each frame.
            let origin = (reach.x.floor(), reach.y.floor());
            let key = ShadowKey::new(
                physical_bounds,
                origin,
                (
                    (reach.x + reach.width).ceil() - origin.0,
                    (reach.y + reach.height).ceil() - origin.1,
                ),
                &radii,
                shadow,
                transformation.scale_factor(),
            );
            // BACKCORD port (patch 18): a large shadow (a card's, a menu's)
            // is kept as its nine slices: the corners whole, each edge one
            // row or column across, and the middle one pixel, which the
            // straight stretches of its edges and its middle repeat
            // exactly. Stock, and with patch 11, a 1400 px card's shadow
            // was worked out pixel by pixel each time anything on the card
            // was drawn again. Every kept shadow is copied in directly,
            // source over, rather than through tiny-skia's pattern
            // pipeline.
            // BACKCORD port (patch 28): its shape and its colour are kept
            // apart, so a glow whose colour moves is only coloured again.
            let reach_pixels = key.pixels;
            let falloff = Falloff::new(physical_bounds, origin, &radii, shadow, transformation);
            if Sliced::size(physical_bounds, origin, reach_pixels, &radii, shadow, transformation)
                > LARGE_SHADOW
            {
                // BACKCORD port (patches 39 and 41): worked out where it
                // shows, as it's drawn, and kept once that pays.
                if !bands.is_empty() {
                    let color = into_color(shadow.color);
                    let origin = (origin.0 as i32, origin.1 as i32);
                    self.glows.draw(key, color, &falloff, origin, &bands, pixels);
                }
            } else if !bands.is_empty()
                && let Some((sliced, kept)) = self.shadows.get(key, shadow.color, || {
                    Sliced::new(
                        physical_bounds,
                        origin,
                        reach_pixels,
                        &radii,
                        shadow,
                        transformation,
                    )
                })
            {
                let origin = (origin.0 as i32, origin.1 as i32);
                for band in bands {
                    sliced.draw(kept, origin, band, pixels);
                }
            }
        }

        // BACKCORD port (patch 12): a one-colour quad with round corners on
        // whole pixels and no border (cards, menus, the picker, buttons and
        // chips) is filled as patch 8's gradient of one colour: only inside
        // the clip rectangle, corners by coverage, no mask. Stock, it went
        // through the anti-aliased path and the window-sized clip mask
        // (`mask_u8`), the picker's whole panel every frame it scrolled.
        if let Background::Color(color) = background
            && (quad.border.width == 0.0 || quad.border.color.a == 0.0)
            && let Some((x, y, width, height)) = whole_pixels(physical_bounds, transformation.scale_factor())
        {
            let straight = [color.b, color.g, color.r, color.a];
            crate::blit::gradient(
                x,
                y,
                width,
                height,
                clip_bounds,
                fill_border_radius
                    .map(|radius| radius * transformation.scale_factor()),
                (0.0, 0.0),
                (1.0, 0.0),
                &[(0.0, straight), (1.0, straight)],
                pixels,
            );
            return;
        }
        // The same with an opaque border round an opaque fill (the picker,
        // menus): the border's colour over the whole quad, then the fill
        // inside it, as the stroke would leave it.
        let scale = transformation.scale_factor();
        let border = quad.border.width * scale;
        // Patch 25: a scaled border is put on whole pixels too, a pixel at
        // the least.
        let border = if (scale - 1.0).abs() >= 0.001 && border > 0.0 {
            border.round().max(1.0)
        } else {
            border
        };
        if let Background::Color(color) = background
            && color.a >= 1.0
            && quad.border.color.a >= 1.0
            && border > 0.0
            && (border - border.round()).abs() < 0.01
            && let Some((x, y, width, height)) = whole_pixels(physical_bounds, transformation.scale_factor())
            && (border.round() as i32) * 2 < width.min(height)
        {
            let border = border.round() as i32;
            let edge = quad.border.color;
            let edge = [edge.b, edge.g, edge.r, edge.a];
            let fill = [color.b, color.g, color.r, color.a];
            let radius = fill_border_radius.map(|radius| radius * scale);
            crate::blit::gradient(
                x, y, width, height, clip_bounds, radius,
                (0.0, 0.0), (1.0, 0.0), &[(0.0, edge), (1.0, edge)], pixels,
            );
            crate::blit::gradient(
                x + border,
                y + border,
                width - border * 2,
                height - border * 2,
                clip_bounds,
                radius.map(|radius| (radius - border as f32).max(0.0)),
                (0.0, 0.0), (1.0, 0.0), &[(0.0, fill), (1.0, fill)], pixels,
            );
            return;
        }
        // BACKCORD port (patch 21): a quad of no colour (an outline drawn over
        // a card, `controls::edged`) fills nothing; stock, its whole area
        // went through the anti-aliased path and the clip mask.
        let clear = matches!(background, Background::Color(color) if color.a <= 0.0);
        // BACKCORD port (patch 32): the path is made only for what's drawn
        // as one, and is drawn only inside the clip.
        let path = rounded_rectangle(quad.bounds, fill_border_radius);
        let transform = into_transform(transformation);
        clipped(&mut self.scratch, pixels, physical_bounds, clip_bounds, |pixels, shift| {
        let placed = transform.post_concat(shift);
        if !clear {
        pixels.fill_path(
            &path,
            &tiny_skia::Paint {
                shader: match background {
                    Background::Color(color) => {
                        tiny_skia::Shader::SolidColor(into_color(*color))
                    }
                    Background::Gradient(Gradient::Linear(linear)) => {
                        let (start, end) =
                            linear.angle.to_distance(&quad.bounds);

                        let stops: Vec<tiny_skia::GradientStop> = linear
                            .stops
                            .into_iter()
                            .flatten()
                            .map(|stop| {
                                tiny_skia::GradientStop::new(
                                    stop.offset,
                                    tiny_skia::Color::from_rgba(
                                        stop.color.b,
                                        stop.color.g,
                                        stop.color.r,
                                        stop.color.a,
                                    )
                                    .expect("Create color"),
                                )
                            })
                            .collect();

                        tiny_skia::LinearGradient::new(
                            tiny_skia::Point {
                                x: start.x,
                                y: start.y,
                            },
                            tiny_skia::Point { x: end.x, y: end.y },
                            if stops.is_empty() {
                                vec![tiny_skia::GradientStop::new(
                                    0.0,
                                    tiny_skia::Color::BLACK,
                                )]
                            } else {
                                stops
                            },
                            tiny_skia::SpreadMode::Pad,
                            tiny_skia::Transform::identity(),
                        )
                        .expect("Create linear gradient")
                    }
                },
                anti_alias: true,
                ..tiny_skia::Paint::default()
            },
            tiny_skia::FillRule::EvenOdd,
            placed,
            None,
        );
        }

        if border_width > 0.0 {
            // Border path is offset by half the border width
            let border_bounds = Rectangle {
                x: quad.bounds.x + border_width / 2.0,
                y: quad.bounds.y + border_width / 2.0,
                width: quad.bounds.width - border_width,
                height: quad.bounds.height - border_width,
            };

            // Make sure the border radius is correct
            let mut border_radius = <[f32; 4]>::from(quad.border.radius);
            let mut is_simple_border = true;

            for radius in &mut border_radius {
                *radius = if *radius == 0.0 {
                    // Path should handle this fine
                    0.0
                } else if *radius > border_width / 2.0 {
                    *radius - border_width / 2.0
                } else {
                    is_simple_border = false;
                    0.0
                }
                .min(border_bounds.width / 2.0)
                .min(border_bounds.height / 2.0);
            }

            // Stroking a path works well in this case
            if is_simple_border {
                let border_path =
                    rounded_rectangle(border_bounds, border_radius);
                pixels.stroke_path(
                    &border_path,
                    &tiny_skia::Paint {
                        shader: tiny_skia::Shader::SolidColor(into_color(
                            quad.border.color,
                        )),
                        anti_alias: true,
                        ..tiny_skia::Paint::default()
                    },
                    &tiny_skia::Stroke {
                        width: border_width,
                        ..tiny_skia::Stroke::default()
                    },
                    placed,
                    None,
                );
            } else {
                // Draw corners that have too small border radii as having no border radius,
                // but mask them with the rounded rectangle with the correct border radius.
                // BACKCORD port (patch 32): one under a pixel across, as
                // it grows from nothing, has a pixel; stock panicked.
                let (temp_width, temp_height) = (
                    (quad.bounds.width as u32).max(1),
                    (quad.bounds.height as u32).max(1),
                );
                let mut temp_pixmap =
                    tiny_skia::Pixmap::new(temp_width, temp_height).unwrap();

                let mut quad_mask =
                    tiny_skia::Mask::new(temp_width, temp_height).unwrap();

                let zero_bounds = Rectangle {
                    x: 0.0,
                    y: 0.0,
                    width: quad.bounds.width,
                    height: quad.bounds.height,
                };
                let path = rounded_rectangle(zero_bounds, fill_border_radius);

                quad_mask.fill_path(
                    &path,
                    tiny_skia::FillRule::EvenOdd,
                    true,
                    transform,
                );
                let path_bounds = Rectangle {
                    x: border_width / 2.0,
                    y: border_width / 2.0,
                    width: quad.bounds.width - border_width,
                    height: quad.bounds.height - border_width,
                };

                let border_radius_path =
                    rounded_rectangle(path_bounds, border_radius);

                temp_pixmap.stroke_path(
                    &border_radius_path,
                    &tiny_skia::Paint {
                        shader: tiny_skia::Shader::SolidColor(into_color(
                            quad.border.color,
                        )),
                        anti_alias: true,
                        ..tiny_skia::Paint::default()
                    },
                    &tiny_skia::Stroke {
                        width: border_width,
                        ..tiny_skia::Stroke::default()
                    },
                    transform,
                    Some(&quad_mask),
                );

                pixels.draw_pixmap(
                    quad.bounds.x as i32,
                    quad.bounds.y as i32,
                    temp_pixmap.as_ref(),
                    &tiny_skia::PixmapPaint::default(),
                    placed,
                    None,
                );
            }
        }
        });
    }

    pub fn draw_text(
        &mut self,
        text: &Text,
        transformation: Transformation,
        pixels: &mut tiny_skia::PixmapMut<'_>,
        clip_bounds: Rectangle,
    ) {
        match text {
            Text::Paragraph {
                paragraph,
                position,
                color,
                clip_bounds: local_clip_bounds,
                transformation: local_transformation,
            } => {
                let transformation = transformation * *local_transformation;
                let Some(clip_bounds) = clip_bounds
                    .intersection(&(*local_clip_bounds * transformation))
                else {
                    return;
                };

                let physical_bounds =
                    Rectangle::new(*position, paragraph.min_bounds)
                        * transformation;

                if !clip_bounds.intersects(&physical_bounds) {
                    return;
                }

                self.text_pipeline.draw_paragraph(
                    paragraph,
                    *position,
                    *color,
                    pixels,
                    clip_bounds,
                    transformation,
                );
            }
            Text::Editor {
                editor,
                position,
                color,
                clip_bounds: local_clip_bounds,
                transformation: local_transformation,
            } => {
                let transformation = transformation * *local_transformation;
                let Some(clip_bounds) = clip_bounds
                    .intersection(&(*local_clip_bounds * transformation))
                else {
                    return;
                };

                let physical_bounds =
                    Rectangle::new(*position, editor.bounds) * transformation;

                if !clip_bounds.intersects(&physical_bounds) {
                    return;
                }

                self.text_pipeline.draw_editor(
                    editor,
                    *position,
                    *color,
                    pixels,
                    clip_bounds,
                    transformation,
                );
            }
            Text::Cached {
                content,
                bounds,
                color,
                size,
                line_height,
                font,
                align_x,
                align_y,
                shaping,
                clip_bounds: local_clip_bounds,
            } => {
                // BACKCORD port (patch 30): inside its own clip, which its
                // damage is counted in; stock drew past it.
                let Some(clip_bounds) =
                    clip_bounds.intersection(&(*local_clip_bounds * transformation))
                else {
                    return;
                };

                self.text_pipeline.draw_cached(
                    content,
                    *bounds,
                    *color,
                    *size,
                    *line_height,
                    *font,
                    *align_x,
                    *align_y,
                    *shaping,
                    pixels,
                    clip_bounds,
                    transformation,
                );
            }
            Text::Raw {
                raw,
                transformation: local_transformation,
            } => {
                let Some(buffer) = raw.buffer.upgrade() else {
                    return;
                };

                let transformation = transformation * *local_transformation;
                let (width, height) = buffer.size();

                let physical_bounds = Rectangle::new(
                    raw.position,
                    Size::new(
                        width.unwrap_or(clip_bounds.width),
                        height.unwrap_or(clip_bounds.height),
                    ),
                ) * transformation;

                if !clip_bounds.intersects(&physical_bounds) {
                    return;
                }

                self.text_pipeline.draw_raw(
                    &buffer,
                    raw.position,
                    raw.color,
                    pixels,
                    clip_bounds,
                    transformation,
                );
            }
        }
    }

    pub fn draw_primitive(
        &mut self,
        primitive: &Primitive,
        transformation: Transformation,
        pixels: &mut tiny_skia::PixmapMut<'_>,
        clip_bounds: Rectangle,
    ) {
        match primitive {
            Primitive::Fill { path, paint, rule } => {
                let physical_bounds = {
                    let bounds = path.bounds();

                    Rectangle {
                        x: bounds.x(),
                        y: bounds.y(),
                        width: bounds.width(),
                        height: bounds.height(),
                    } * transformation
                };

                if !clip_bounds.intersects(&physical_bounds) {
                    return;
                }

                let transform = into_transform(transformation);
                clipped(&mut self.scratch, pixels, physical_bounds, clip_bounds, |pixels, shift| {
                    pixels.fill_path(path, paint, *rule, transform.post_concat(shift), None);
                });
            }
            Primitive::Stroke {
                path,
                paint,
                stroke,
            } => {
                let physical_bounds = {
                    let bounds = path.bounds();

                    Rectangle {
                        x: bounds.x() - stroke.width / 2.0,
                        y: bounds.y() - stroke.width / 2.0,
                        width: bounds.width() + stroke.width,
                        height: bounds.height() + stroke.width,
                    } * transformation
                };

                if !clip_bounds.intersects(&physical_bounds) {
                    return;
                }

                let transform = into_transform(transformation);
                clipped(&mut self.scratch, pixels, physical_bounds, clip_bounds, |pixels, shift| {
                    pixels.stroke_path(path, paint, stroke, transform.post_concat(shift), None);
                });
            }
        }
    }

    pub fn draw_image(
        &mut self,
        image: &Image,
        _transformation: Transformation,
        _pixels: &mut tiny_skia::PixmapMut<'_>,
        _clip_bounds: Rectangle,
    ) {
        match image {
            #[cfg(feature = "image")]
            Image::Raster { image, bounds, clip_bounds } => {
                // BACKCORD port (patch 32): where a turned picture reaches;
                // stock took it unturned, and left its corners out.
                let physical_bounds = (*bounds * _transformation).rotate(image.rotation);
                let Some(_clip_bounds) =
                    picture_clip(physical_bounds, *clip_bounds * _transformation, _clip_bounds)
                else {
                    return;
                };

                if !_clip_bounds.intersects(&physical_bounds) {
                    return;
                }

                let center = physical_bounds.center();
                let radians = f32::from(image.rotation);

                let transform = into_transform(_transformation).post_rotate_at(
                    radians.to_degrees(),
                    center.x,
                    center.y,
                );
                // BACKCORD port: for the one-to-one copy; each corner's
                // own radius (round 3).
                let radius = {
                    let radius = image.border_radius;
                    [
                        radius.top_left,
                        radius.top_right,
                        radius.bottom_right,
                        radius.bottom_left,
                    ]
                    .map(|radius| radius * _transformation.scale_factor())
                };
                let raster = &mut self.raster_pipeline;
                let mut draw = |pixels: &mut tiny_skia::PixmapMut<'_>, transform| {
                    raster.draw(
                        &image.handle,
                        image.filter_method,
                        *bounds,
                        image.opacity,
                        pixels,
                        transform,
                        _clip_bounds,
                        radius,
                    );
                };
                if crate::raster::unrotated(transform) {
                    // Copied in inside the clip.
                    draw(_pixels, transform);
                } else {
                    clipped(&mut self.scratch, _pixels, physical_bounds, _clip_bounds, |pixels, shift| {
                        draw(pixels, transform.post_concat(shift));
                    });
                }
            }
            #[cfg(feature = "svg")]
            Image::Vector { svg, bounds, clip_bounds } => {
                let physical_bounds = *bounds * _transformation;
                let Some(_clip_bounds) =
                    picture_clip(physical_bounds, *clip_bounds * _transformation, _clip_bounds)
                else {
                    return;
                };

                if !_clip_bounds.intersects(&physical_bounds) {
                    return;
                }

                let transform = into_transform(_transformation);
                let vector = &mut self.vector_pipeline;
                clipped(&mut self.scratch, _pixels, physical_bounds, _clip_bounds, |pixels, shift| {
                    vector.draw(
                        &svg.handle,
                        svg.color,
                        *bounds,
                        svg.opacity,
                        pixels,
                        transform,
                        shift,
                    );
                });
            }
            #[cfg(not(feature = "image"))]
            Image::Raster { .. } => {
                log::warn!(
                    "Unsupported primitive in `iced_tiny_skia`: {image:?}",
                );
            }
            #[cfg(not(feature = "svg"))]
            Image::Vector { .. } => {
                log::warn!(
                    "Unsupported primitive in `iced_tiny_skia`: {image:?}",
                );
            }
        }
    }

    /// After a frame of `layers` at `scale_factor`.
    /// BACKCORD port (patch 40): whether a picture is opaque all over.
    pub fn opaque(&self, _image: &crate::core::Image) -> bool {
        #[cfg(feature = "image")]
        return self.raster_pipeline.opaque(&_image.handle);
        #[cfg(not(feature = "image"))]
        false
    }

    pub fn trim(&mut self, _layers: &[crate::Layer], _scale_factor: f32) {
        self.text_pipeline.trim_cache();
        self.glows.trim();

        // BACKCORD port (patch 24): the pictures in the frame's layers keep
        // their scaled copies, drawn this time or not.
        #[cfg(feature = "image")]
        {
            let shown = _layers
                .iter()
                .flat_map(|layer| &layer.images)
                .filter_map(|image| match image {
                    Image::Raster { image, bounds, .. } => {
                        Some(crate::raster::shown_at(image, *bounds, _scale_factor))
                    }
                    #[allow(unreachable_patterns)]
                    _ => None,
                })
                .collect();
            self.raster_pipeline.trim_cache(&shown);
        }

        #[cfg(feature = "svg")]
        self.vector_pipeline.trim_cache();
    }
}

/// `bounds` (in the frame's pixels) as whole pixels, when they are: x, y,
/// width, height. BACKCORD port (patch 25): at a scale other than 1 (a
/// zoom, a desktop's 125%), whose quads seldom fall on whole pixels, each
/// edge is put on the nearest pixel's, as the pictures are, so neighbours
/// still meet. Stock, every such quad went through the anti-aliased path
/// and the clip mask.
fn whole_pixels(bounds: Rectangle, scale: f32) -> Option<(i32, i32, i32, i32)> {
    let values = [bounds.x, bounds.y, bounds.width, bounds.height];
    if (scale - 1.0).abs() >= 0.001 {
        let (left, top) = (bounds.x.round() as i32, bounds.y.round() as i32);
        let right = (bounds.x + bounds.width).round() as i32;
        let bottom = (bounds.y + bounds.height).round() as i32;
        return (right > left && bottom > top).then_some((left, top, right - left, bottom - top));
    }
    values
        .iter()
        .all(|value| (value - value.round()).abs() < 0.01)
        .then(|| {
            let [x, y, width, height] = values.map(|value| value.round() as i32);
            (x, y, width, height)
        })
}

pub fn into_color(color: Color) -> tiny_skia::Color {
    tiny_skia::Color::from_rgba(color.b, color.g, color.r, color.a)
        .expect("Convert color from iced to tiny_skia")
}

fn into_transform(transformation: Transformation) -> tiny_skia::Transform {
    let translation = transformation.translation();

    tiny_skia::Transform {
        sx: transformation.scale_factor(),
        kx: 0.0,
        ky: 0.0,
        sy: transformation.scale_factor(),
        tx: translation.x,
        ty: translation.y,
    }
}

/// BACKCORD port: `pub(crate)` for `raster.rs`'s rounded pictures (patch 10).
pub(crate) fn rounded_rectangle(
    bounds: Rectangle,
    border_radius: [f32; 4],
) -> tiny_skia::Path {
    let [top_left, top_right, bottom_right, bottom_left] = border_radius;

    if top_left == 0.0
        && top_right == 0.0
        && bottom_right == 0.0
        && bottom_left == 0.0
    {
        return tiny_skia::PathBuilder::from_rect(
            tiny_skia::Rect::from_xywh(
                bounds.x,
                bounds.y,
                bounds.width,
                bounds.height,
            )
            .expect("Build quad rectangle"),
        );
    }

    if top_left == top_right
        && top_left == bottom_right
        && top_left == bottom_left
        && top_left == bounds.width / 2.0
        && top_left == bounds.height / 2.0
    {
        return tiny_skia::PathBuilder::from_circle(
            bounds.x + bounds.width / 2.0,
            bounds.y + bounds.height / 2.0,
            top_left,
        )
        .expect("Build circle path");
    }

    let mut builder = tiny_skia::PathBuilder::new();

    builder.move_to(bounds.x + top_left, bounds.y);
    builder.line_to(bounds.x + bounds.width - top_right, bounds.y);

    if top_right > 0.0 {
        arc_to(
            &mut builder,
            bounds.x + bounds.width - top_right,
            bounds.y,
            bounds.x + bounds.width,
            bounds.y + top_right,
            top_right,
        );
    }

    maybe_line_to(
        &mut builder,
        bounds.x + bounds.width,
        bounds.y + bounds.height - bottom_right,
    );

    if bottom_right > 0.0 {
        arc_to(
            &mut builder,
            bounds.x + bounds.width,
            bounds.y + bounds.height - bottom_right,
            bounds.x + bounds.width - bottom_right,
            bounds.y + bounds.height,
            bottom_right,
        );
    }

    maybe_line_to(
        &mut builder,
        bounds.x + bottom_left,
        bounds.y + bounds.height,
    );

    if bottom_left > 0.0 {
        arc_to(
            &mut builder,
            bounds.x + bottom_left,
            bounds.y + bounds.height,
            bounds.x,
            bounds.y + bounds.height - bottom_left,
            bottom_left,
        );
    }

    maybe_line_to(&mut builder, bounds.x, bounds.y + top_left);

    if top_left > 0.0 {
        arc_to(
            &mut builder,
            bounds.x,
            bounds.y + top_left,
            bounds.x + top_left,
            bounds.y,
            top_left,
        );
    }

    builder.finish().expect("Build rounded rectangle path")
}

fn maybe_line_to(path: &mut tiny_skia::PathBuilder, x: f32, y: f32) {
    if path.last_point() != Some(tiny_skia::Point { x, y }) {
        path.line_to(x, y);
    }
}

fn arc_to(
    path: &mut tiny_skia::PathBuilder,
    x_from: f32,
    y_from: f32,
    x_to: f32,
    y_to: f32,
    radius: f32,
) {
    let svg_arc = kurbo::SvgArc {
        from: kurbo::Point::new(f64::from(x_from), f64::from(y_from)),
        to: kurbo::Point::new(f64::from(x_to), f64::from(y_to)),
        radii: kurbo::Vec2::new(f64::from(radius), f64::from(radius)),
        x_rotation: 0.0,
        large_arc: false,
        sweep: true,
    };

    match kurbo::Arc::from_svg_arc(&svg_arc) {
        Some(arc) => {
            arc.to_cubic_beziers(0.1, |p1, p2, p| {
                path.cubic_to(
                    p1.x as f32,
                    p1.y as f32,
                    p2.x as f32,
                    p2.y as f32,
                    p.x as f32,
                    p.y as f32,
                );
            });
        }
        None => {
            path.line_to(x_to, y_to);
        }
    }
}

#[inline(always)]
fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let x = ((x - a) / (b - a)).clamp(0.0, 1.0);

    x * x * (3.0 - 2.0 * x)
}

/// The distance stock works out, which the tests compare with.
#[cfg(test)]
fn rounded_box_sdf(
    to_center: crate::core::Vector,
    size: tiny_skia::Size,
    radii: &[f32],
) -> f32 {
    let radius = match (to_center.x > 0.0, to_center.y > 0.0) {
        (true, true) => radii[2],
        (true, false) => radii[1],
        (false, true) => radii[3],
        (false, false) => radii[0],
    };

    let x = (to_center.x.abs() - size.width() + radius).max(0.0);
    let y = (to_center.y.abs() - size.height() + radius).max(0.0);

    (x.powf(2.0) + y.powf(2.0)).sqrt() - radius
}

/// BACKCORD port (patch 42): what a picture reaching `bounds` may draw in:
/// the region's `clip`, and its `own` where it's larger than that, as a
/// cropped one is; stock left its own out. One that fits its own isn't cut by
/// it, as the two may round to whole pixels differently.
pub(crate) fn picture_clip(
    bounds: Rectangle,
    own: Rectangle,
    clip: Rectangle,
) -> Option<Rectangle> {
    // Scaled, the same edge may come out a hair apart.
    if bounds.is_within(&own.expand(0.01)) {
        Some(clip)
    } else {
        own.intersection(&clip)
    }
}

/// The pixels `clipped` draws at a time, four bytes each: a quarter of a
/// megabyte, whatever the window's size.
const STRIP_PIXELS: u32 = 64 * 1024;

/// BACKCORD port (patch 32): draws what reaches `bounds` with tiny-skia,
/// inside `clip` alone (both in the frame's pixels). What lies within the
/// clip is drawn onto the frame. For what doesn't, the part of the frame it
/// shows in is copied out, drawn on, moved there by the transform handed to
/// `draw`, and copied back, a strip at a time. Stock drew all of it through
/// a mask of the window's size: a panel's edge or a turned picture cost its
/// whole area for every small region that touched it, and the mask was filled
/// again for every layer in every region, whether anything there needed it.
fn clipped(
    scratch: &mut Vec<u32>,
    pixels: &mut tiny_skia::PixmapMut<'_>,
    bounds: Rectangle,
    clip: Rectangle,
    mut draw: impl FnMut(&mut tiny_skia::PixmapMut<'_>, tiny_skia::Transform),
) {
    if bounds.is_within(&clip) {
        draw(pixels, tiny_skia::Transform::identity());
        return;
    }
    let edge = |value: f32, limit: u32| (value.max(0.0) as u32).min(limit);
    let (width, height) = (pixels.width(), pixels.height());
    let left = edge((bounds.x.floor() - 1.0).max(clip.x.round()), width);
    let top = edge((bounds.y.floor() - 1.0).max(clip.y.round()), height);
    let right = edge(
        ((bounds.x + bounds.width).ceil() + 1.0).min((clip.x + clip.width).round()),
        width,
    );
    let bottom = edge(
        ((bounds.y + bounds.height).ceil() + 1.0).min((clip.y + clip.height).round()),
        height,
    );
    if left >= right || top >= bottom {
        return;
    }
    let across = right - left;
    let rows = (STRIP_PIXELS / across).max(1);
    let line = |row: u32| {
        let from = row as usize * width as usize + left as usize;
        from..from + across as usize
    };
    let frame: &mut [u32] = bytemuck::cast_slice_mut(pixels.data_mut());
    for from in (top..bottom).step_by(rows as usize) {
        let to = (from + rows).min(bottom);
        scratch.clear();
        for row in from..to {
            scratch.extend_from_slice(&frame[line(row)]);
        }
        let Some(mut part) = tiny_skia::PixmapMut::from_bytes(
            bytemuck::cast_slice_mut(scratch.as_mut_slice()),
            across,
            to - from,
        ) else {
            return;
        };
        draw(
            &mut part,
            tiny_skia::Transform::from_translate(-(left as f32), -(from as f32)),
        );
        for (row, drawn) in (from..to).zip(scratch.chunks_exact(across as usize)) {
            frame[line(row)].copy_from_slice(drawn);
        }
    }
}

/// How many shadows' shapes the engine keeps worked out: the hover bar's, a
/// menu's, a card's, and the neon glows', two to each person speaking. With
/// more on screen than are kept, every one was worked out on every frame.
const SHADOWS_KEPT: usize = 64;

/// How many colours of one shape are kept: those speaking at once, each in
/// their own. One more is only coloured again.
const TINTS_KEPT: usize = 4;

/// The pixels kept of all shadows at most, four bytes each: a megabyte. One
/// shadow takes a few thousand.
const SHADOW_PIXELS_KEPT: usize = 256 * 1024;

/// BACKCORD port (patch 39): a shadow with more pixels to keep than this, a
/// wide glow round something small, isn't kept. A few of them were more than
/// all the room there is, so each threw the others out and every one was
/// worked out whole on every frame.
const LARGE_SHADOW: usize = 16 * 1024;

/// BACKCORD port (patch 28): the shadows worked out lately; the one drawn
/// longest ago goes first.
#[derive(Debug, Default)]
struct Shadows {
    shapes: Vec<Shape>,
    /// The shadows drawn so far, which tells when each was drawn last.
    clock: u64,
    /// The shapes worked out and the colourings made, for the tests.
    #[cfg(test)]
    made: (usize, usize),
}

/// A shadow's shape, and its pixels in each colour it was drawn in lately.
#[derive(Debug)]
struct Shape {
    key: ShadowKey,
    sliced: Sliced,
    tints: Vec<Tint>,
    used: u64,
}

/// A shape's kept pixels in one colour, premultiplied, in the frame's byte
/// order.
#[derive(Debug)]
struct Tint {
    color: [u32; 4],
    pixels: Vec<u32>,
    used: u64,
}

impl Shadows {
    /// The shadow of this shape in `color`, worked out by `work_out` when
    /// its shape isn't kept, and coloured when it isn't in that colour.
    fn get(
        &mut self,
        key: ShadowKey,
        color: Color,
        work_out: impl FnOnce() -> Option<Sliced>,
    ) -> Option<(&Sliced, &[u32])> {
        self.clock += 1;
        let clock = self.clock;
        let bits = [color.r, color.g, color.b, color.a].map(f32::to_bits);
        let mut grew = false;

        let at = match self.shapes.iter().position(|shape| shape.key == key) {
            Some(at) => at,
            None => {
                self.shapes.push(Shape {
                    key,
                    sliced: work_out()?,
                    tints: Vec::new(),
                    used: clock,
                });
                grew = true;
                #[cfg(test)]
                {
                    self.made.0 += 1;
                }
                self.shapes.len() - 1
            }
        };
        let shape = &mut self.shapes[at];
        shape.used = clock;
        if let Some(tint) = shape.tints.iter_mut().find(|tint| tint.color == bits) {
            tint.used = clock;
        } else {
            // A large one keeps fewer colours, so no single shape takes
            // more than half of what's kept.
            let size = shape.sliced.alphas.len().max(1);
            let most = (SHADOW_PIXELS_KEPT / 2 / size)
                .saturating_sub(1)
                .clamp(1, TINTS_KEPT);
            // The room of the colour that goes is used again.
            let mut pixels = Vec::new();
            while shape.tints.len() >= most {
                let Some(oldest) = oldest(shape.tints.iter().map(|tint| tint.used)) else {
                    break;
                };
                pixels = shape.tints.swap_remove(oldest).pixels;
            }
            shape.sliced.colour(into_color(color), &mut pixels);
            shape.tints.push(Tint {
                color: bits,
                pixels,
                used: clock,
            });
            grew = true;
            #[cfg(test)]
            {
                self.made.1 += 1;
            }
        }

        // The one just drawn is the newest, so it's never what goes.
        while grew
            && self.shapes.len() > 1
            && (self.shapes.len() > SHADOWS_KEPT || self.pixels() > SHADOW_PIXELS_KEPT)
        {
            let Some(oldest) = oldest(self.shapes.iter().map(|shape| shape.used)) else {
                break;
            };
            let _ = self.shapes.swap_remove(oldest);
        }

        let shape = self.shapes.iter().find(|shape| shape.used == clock)?;
        let tint = shape.tints.iter().find(|tint| tint.used == clock)?;
        Some((&shape.sliced, &tint.pixels))
    }

    /// The pixels kept in all, each shape's alphas and its colours.
    fn pixels(&self) -> usize {
        self.shapes
            .iter()
            .map(|shape| shape.sliced.alphas.len() * (1 + shape.tints.len()))
            .sum()
    }
}

/// Which was used the longest ago.
fn oldest(used: impl Iterator<Item = u64>) -> Option<usize> {
    used.enumerate()
        .min_by_key(|(_, used)| *used)
        .map(|(at, _)| at)
}

/// A shadow's shape, which how dark each of its pixels is follows from
/// wholly; its colour is kept apart (patch 28).
#[derive(Debug, Clone, Copy, PartialEq)]
struct ShadowKey {
    /// The quad's size, its place within its pixel from the shadow's
    /// corner, and the shadow's size in whole pixels.
    size: (u32, u32),
    within: (u32, u32),
    pixels: (u32, u32),
    radii: [u32; 4],
    blur: u32,
    offset: (u32, u32),
}

impl ShadowKey {
    fn new(
        bounds: Rectangle,
        origin: (f32, f32),
        pixels: (f32, f32),
        radii: &[f32],
        shadow: crate::core::Shadow,
        scale: f32,
    ) -> Self {
        let mut corners = [0; 4];
        for (corner, radius) in corners.iter_mut().zip(radii) {
            *corner = radius.to_bits();
        }
        Self {
            size: (bounds.width.to_bits(), bounds.height.to_bits()),
            within: ((bounds.x - origin.0).to_bits(), (bounds.y - origin.1).to_bits()),
            pixels: (pixels.0 as u32, pixels.1 as u32),
            radii: corners,
            blur: (shadow.blur_radius * scale).to_bits(),
            offset: ((shadow.offset.x * scale).to_bits(), (shadow.offset.y * scale).to_bits()),
        }
    }
}

/// BACKCORD port (patch 18): one axis of a shadow's reach, as its slices
/// keep it. Its pixels from `start` to `end`, both in, lie along the
/// straight stretch of the shadow's edges, where every pixel across is the
/// same, and are kept as the one at `start`. Pixels are counted from the
/// reach's corner.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Slices {
    start: u32,
    end: u32,
}

impl Slices {
    /// Along an axis of `pixels` from `origin`, of a box from `near` to
    /// `far` (offset included) whose corners take `corner` at most.
    fn new(origin: f32, pixels: u32, near: f32, far: f32, corner: f32) -> Self {
        // A pixel at `origin + i` is straight across when it's `corner` or
        // more inside both ends.
        let start = (near + corner - origin).ceil().max(0.0);
        let end = (far - corner - origin).floor().min(pixels as f32 - 1.0);
        if end > start {
            Self {
                start: start as u32,
                end: end as u32,
            }
        } else {
            Self { start: 0, end: 0 }
        }
    }

    /// How many pixels are kept of `pixels`.
    fn kept(self, pixels: u32) -> u32 {
        pixels - (self.end - self.start)
    }

    /// The pixel of the reach a kept one stands for.
    fn whole(self, kept: u32) -> u32 {
        if kept <= self.start {
            kept
        } else {
            kept + (self.end - self.start)
        }
    }

    /// The kept pixel that stands for a pixel of the reach.
    fn kept_at(self, whole: u32) -> u32 {
        if whole < self.start {
            whole
        } else if whole <= self.end {
            self.start
        } else {
            whole - (self.end - self.start)
        }
    }
}

/// BACKCORD port (patches 17, 18 and 28): how much of its colour each of a
/// shadow's pixels takes, as kept: its nine slices (whole when it has no
/// straight stretch).
#[derive(Debug)]
struct Sliced {
    alphas: Vec<f32>,
    width: u32,
    x: Slices,
    y: Slices,
}

impl Sliced {
    /// The slices of a shadow's reach, `width` by `height` pixels from
    /// `origin`.
    fn slices(
        physical_bounds: Rectangle,
        origin: (f32, f32),
        (width, height): (u32, u32),
        radii: &[f32],
        shadow: crate::core::Shadow,
        transformation: Transformation,
    ) -> (Slices, Slices) {
        let scale = transformation.scale_factor();
        let corner = radii.iter().fold(0.0f32, |most, radius| most.max(*radius));
        let (offset_x, offset_y) = (shadow.offset.x * scale, shadow.offset.y * scale);
        let x = Slices::new(
            origin.0,
            width,
            physical_bounds.x + offset_x,
            physical_bounds.x + offset_x + physical_bounds.width,
            corner,
        );
        let y = Slices::new(
            origin.1,
            height,
            physical_bounds.y + offset_y,
            physical_bounds.y + offset_y + physical_bounds.height,
            corner,
        );
        (x, y)
    }

    /// How many pixels it would keep.
    fn size(
        physical_bounds: Rectangle,
        origin: (f32, f32),
        (width, height): (u32, u32),
        radii: &[f32],
        shadow: crate::core::Shadow,
        transformation: Transformation,
    ) -> usize {
        let (x, y) =
            Self::slices(physical_bounds, origin, (width, height), radii, shadow, transformation);
        x.kept(width) as usize * y.kept(height) as usize
    }

    /// Works the shadow out over its reach, `width` by `height` pixels
    /// from `origin`, keeping one pixel of each straight stretch.
    fn new(
        physical_bounds: Rectangle,
        origin: (f32, f32),
        (width, height): (u32, u32),
        radii: &[f32],
        shadow: crate::core::Shadow,
        transformation: Transformation,
    ) -> Option<Self> {
        let (x, y) = Self::slices(physical_bounds, origin, (width, height), radii, shadow, transformation);
        let (kept_width, kept_height) = (x.kept(width), y.kept(height));
        if kept_width == 0 || kept_height == 0 {
            return None;
        }
        let _ = tiny_skia::Size::from_wh(physical_bounds.width / 2.0, physical_bounds.height / 2.0)?;
        let falloff = Falloff::new(physical_bounds, origin, radii, shadow, transformation);
        let columns: Vec<f32> = (0..kept_width).map(|column| x.whole(column) as f32).collect();
        let mut alphas = vec![0.0; (kept_width * kept_height) as usize];
        for (row, alphas) in alphas.chunks_exact_mut(kept_width as usize).enumerate() {
            falloff.row(y.whole(row as u32) as f32, &columns, alphas);
        }
        Some(Self {
            alphas,
            width: kept_width,
            x,
            y,
        })
    }

    /// BACKCORD port (patch 28): its kept pixels in `color` into `pixels`,
    /// premultiplied in the frame's byte order: a multiplication or so each,
    /// where working the shape out takes a root and a curve.
    fn colour(&self, color: tiny_skia::Color, pixels: &mut Vec<u32>) {
        pixels.clear();
        pixels.resize(self.alphas.len(), 0);
        colour(color, &self.alphas, pixels);
    }

    /// Lays the shadow, its reach's corner at `origin` and its pixels
    /// `kept` ([`Self::colour`]), over `band` (whole pixels inside the
    /// frame), source over.
    fn draw(&self, kept: &[u32], origin: (i32, i32), band: Rectangle, pixels: &mut tiny_skia::PixmapMut<'_>) {
        let (frame_width, frame_height) = (pixels.width() as i32, pixels.height() as i32);
        let left = (band.x as i32).max(origin.0).max(0);
        let top = (band.y as i32).max(origin.1).max(0);
        let right = ((band.x + band.width) as i32).min(frame_width);
        let bottom = ((band.y + band.height) as i32).min(frame_height);
        let reach_width = self.x.whole(self.width - 1) as i32 + 1;
        let reach_height = self.y.whole(kept.len() as u32 / self.width - 1) as i32 + 1;
        let right = right.min(origin.0 + reach_width);
        let bottom = bottom.min(origin.1 + reach_height);
        if left >= right || top >= bottom {
            return;
        }
        let stride = frame_width as usize;
        let frame: &mut [u32] = bytemuck::cast_slice_mut(pixels.data_mut());
        let (first, last) = ((left - origin.0) as u32, (right - origin.0) as u32);
        // The run of the row before the straight stretch, along it, after it.
        let straight = (
            first.max(self.x.start).min(last),
            (self.x.end + 1).max(first).min(last),
        );
        let straight = if self.x.end > self.x.start {
            straight
        } else {
            (last, last)
        };
        for row in top..bottom {
            let kept_row = self.y.kept_at((row - origin.1) as u32) as usize;
            let source = &kept[kept_row * self.width as usize..][..self.width as usize];
            let target = &mut frame[row as usize * stride..][..stride];
            let mut at = first;
            while at < last {
                if at == straight.0 && straight.1 > straight.0 {
                    let pixel = source[self.x.start as usize];
                    let from = (origin.0 + at as i32) as usize;
                    let to = (origin.0 + straight.1 as i32) as usize;
                    crate::blit::over_run(pixel, &mut target[from..to]);
                    at = straight.1;
                    continue;
                }
                let target = &mut target[(origin.0 + at as i32) as usize];
                *target = crate::blit::over(source[self.x.kept_at(at) as usize], *target);
                at += 1;
            }
        }
    }
}

/// BACKCORD port (patch 39): `color` at each of `alphas`, premultiplied in
/// the frame's byte order, as tiny-skia makes it. The colour's own channels
/// are made once, and what's left has no branch, so several pixels are worked
/// out at a time.
#[inline(always)]
fn colour(color: tiny_skia::Color, alphas: &[f32], pixels: &mut [u32]) {
    let whole = color.to_color_u8();
    let [red, green, blue] = [whole.red(), whole.green(), whole.blue()].map(u32::from);
    let opacity = color.alpha();
    for (alpha, pixel) in alphas.iter().zip(pixels) {
        // At most 255.5, so the lower bits are the byte.
        let alpha = (opacity * alpha.clamp(0.0, 1.0) * 255.0 + 0.5) as i32 as u32 & 0xff;
        let times = |channel: u32| {
            let product = channel * alpha + 128;
            (product + (product >> 8)) >> 8
        };
        *pixel = (times(red) | times(green) << 8 | times(blue) << 16 | alpha << 24).to_le();
    }
}

/// BACKCORD port (patch 39): how dark a shadow is at each pixel of its reach,
/// counted from the reach's corner: stock's curve, its corners' radii picked
/// with no branch, so a row is worked out several pixels at a time.
#[derive(Debug, Clone, Copy)]
struct Falloff {
    origin: (f32, f32),
    corner: (f32, f32),
    offset: (f32, f32),
    half: (f32, f32),
    radii: [f32; 4],
    blur: f32,
}

impl Falloff {
    fn new(
        physical_bounds: Rectangle,
        origin: (f32, f32),
        radii: &[f32],
        shadow: crate::core::Shadow,
        transformation: Transformation,
    ) -> Self {
        let scale = transformation.scale_factor();
        Self {
            origin,
            corner: (physical_bounds.x, physical_bounds.y),
            offset: (shadow.offset.x * scale, shadow.offset.y * scale),
            half: (physical_bounds.width / 2.0, physical_bounds.height / 2.0),
            radii: std::array::from_fn(|corner| radii[corner]),
            blur: shadow.blur_radius * scale,
        }
    }

    /// The alphas of the row `row` at `columns`.
    #[inline(always)]
    fn row(&self, row: f32, columns: &[f32], alphas: &mut [f32]) {
        let y = self.origin.1 + row - self.corner.1 - self.offset.1 - self.half.1;
        let [top_left, top_right, bottom_right, bottom_left] = self.radii;
        let (left, right) =
            if y > 0.0 { (bottom_left, bottom_right) } else { (top_left, top_right) };
        for (column, alpha) in columns.iter().zip(alphas) {
            let x = self.origin.0 + column - self.corner.0 - self.offset.0 - self.half.0;
            let radius = if x > 0.0 { right } else { left };
            let across = (x.abs() - self.half.0 + radius).max(0.0);
            let down = (y.abs() - self.half.1 + radius).max(0.0);
            let distance = ((across * across + down * down).sqrt() - radius).max(0.0);
            *alpha = 1.0 - smoothstep(-self.blur, self.blur, distance);
        }
    }

    /// How far from the box a shadow of `opacity` is dark enough to change a
    /// pixel, and a little more. Its curve only falls, so what's further
    /// changes none.
    fn seen(&self, opacity: f32) -> f32 {
        let (mut near, mut far) = (0.0, self.blur);
        for _ in 0..12 {
            let middle = (near + far) / 2.0;
            let alpha = 1.0 - smoothstep(-self.blur, self.blur, middle);
            if opacity * alpha * 255.0 + 0.5 < 0.999 {
                far = middle;
            } else {
                near = middle;
            }
        }
        far + 1.0
    }

    /// The first of `columns`, one after another, and the one past the last,
    /// that are within `reach` of the box in the row `row`.
    fn shows(&self, row: f32, columns: &[f32], reach: f32) -> (usize, usize) {
        let y = self.origin.1 + row - self.corner.1 - self.offset.1 - self.half.1;
        let down = (y.abs() - self.half.1).max(0.0);
        let squared = reach * reach - down * down;
        // The box's straight edges are nearer than its round corners.
        if squared.is_nan() || squared < 0.0 {
            return (0, 0);
        }
        let across = squared.sqrt() + self.half.0 + 1.0;
        let middle = self.corner.0 + self.offset.0 + self.half.0 - self.origin.0;
        let first = columns.partition_point(|column| *column < middle - across);
        let last = columns.partition_point(|column| *column <= middle + across);
        (first, last.max(first))
    }

    /// Lays the shadow in `color`, its reach's corner at `origin` and
    /// `reach` pixels large, over `band` (whole pixels), source over.
    fn draw(
        &self,
        color: tiny_skia::Color,
        origin: (i32, i32),
        reach: (u32, u32),
        band: Rectangle,
        pixels: &mut tiny_skia::PixmapMut<'_>,
    ) {
        let left = (band.x as i32).max(origin.0).max(0);
        let top = (band.y as i32).max(origin.1).max(0);
        let right = ((band.x + band.width) as i32)
            .min(pixels.width() as i32)
            .min(origin.0 + reach.0 as i32);
        let bottom = ((band.y + band.height) as i32)
            .min(pixels.height() as i32)
            .min(origin.1 + reach.1 as i32);
        if left >= right || top >= bottom {
            return;
        }
        let stride = pixels.width() as usize;
        let frame: &mut [u32] = bytemuck::cast_slice_mut(pixels.data_mut());
        let columns: Vec<f32> = (left..right).map(|column| (column - origin.0) as f32).collect();
        let part = (left as usize..right as usize, top..bottom);
        #[cfg(target_arch = "x86_64")]
        if std::arch::is_x86_feature_detected!("avx2") {
            // SAFETY: the processor has AVX2, all `lay_wide` asks for.
            #[allow(unsafe_code)]
            unsafe { self.lay_wide(color, origin.1, &columns, part, stride, frame) };
            return;
        }
        self.lay(color, origin.1, &columns, part, stride, frame, crate::blit::over_each);
    }

    /// [`Self::lay`], eight pixels at a time rather than four.
    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2")]
    fn lay_wide(
        &self,
        color: tiny_skia::Color,
        from: i32,
        columns: &[f32],
        part: (std::ops::Range<usize>, std::ops::Range<i32>),
        stride: usize,
        frame: &mut [u32],
    ) {
        self.lay(color, from, columns, part, stride, frame, |kept, target| {
            crate::blit::over_wide(kept, target);
        });
    }

    /// Lays the shadow over the columns and rows `part` of `frame`,
    /// `columns` being theirs from the reach's corner and `from` its row.
    #[inline(always)]
    fn lay(
        &self,
        color: tiny_skia::Color,
        from: i32,
        columns: &[f32],
        (across, rows): (std::ops::Range<usize>, std::ops::Range<i32>),
        stride: usize,
        frame: &mut [u32],
        over: impl Fn(&[u32], &mut [u32]),
    ) {
        const AT_ONCE: usize = 64;
        let (mut alphas, mut kept) = ([0.0; AT_ONCE], [0; AT_ONCE]);
        let reach = self.seen(color.alpha());
        for row in rows {
            let target = &mut frame[row as usize * stride..][across.clone()];
            // Only as far as it's dark enough to change a pixel.
            let (first, last) = self.shows((row - from) as f32, columns, reach);
            let (columns, target) = (&columns[first..last], &mut target[first..last]);
            for (columns, target) in columns.chunks(AT_ONCE).zip(target.chunks_mut(AT_ONCE)) {
                let (alphas, kept) = (&mut alphas[..columns.len()], &mut kept[..columns.len()]);
                self.row((row - from) as f32, columns, alphas);
                colour(color, alphas, kept);
                over(kept, target);
            }
        }
    }
}

/// The pixels kept of all wide glows at most, four bytes each: two
/// megabytes. A theme's two glowing eyes take 1.3.
const GLOW_PIXELS_KEPT: usize = 512 * 1024;

/// A glow is kept once it was laid over as many pixels as its own this many
/// times over, looking the same: working it out whole, to copy it in from then
/// on, pays by then.
const GLOW_PAYS: usize = 4;

/// After how many frames that didn't draw it a glow gives up its room to
/// another, and after how many it goes in any case.
const GLOW_RESTS: u64 = 60;
const GLOW_GOES: u64 = 600;

/// BACKCORD port (patch 41): the wide glows ([`LARGE_SHADOW`]) drawn again and
/// again as they were: a still one's pixels are kept, coloured
/// ([`GLOW_PAYS`]). One that moves or changes its colour is only worked out
/// where it shows (patch 39), and so is one there's no room for: none in use
/// goes for it.
#[derive(Debug, Default)]
struct Glows {
    kept: Vec<Glow>,
    /// Those drawn lately and not kept.
    lately: Vec<Laid>,
    frame: u64,
    /// How many were worked out whole, for the tests.
    #[cfg(test)]
    made: usize,
}

/// A glow that isn't kept, and how many pixels it was laid over.
#[derive(Debug)]
struct Laid {
    key: ShadowKey,
    color: [u32; 4],
    pixels: usize,
    drawn: u64,
}

#[derive(Debug)]
struct Glow {
    key: ShadowKey,
    color: [u32; 4],
    /// Its reach's pixels, premultiplied, in the frame's byte order.
    pixels: Vec<u32>,
    drawn: u64,
}

impl Glows {
    fn draw(
        &mut self,
        key: ShadowKey,
        color: tiny_skia::Color,
        falloff: &Falloff,
        origin: (i32, i32),
        bands: &[Rectangle],
        pixels: &mut tiny_skia::PixmapMut<'_>,
    ) {
        let reach = key.pixels;
        let bits = [color.red(), color.green(), color.blue(), color.alpha()].map(f32::to_bits);
        let found = self.kept.iter().position(|glow| glow.key == key && glow.color == bits);
        let Some(at) = found.or_else(|| self.keep(key, color, bits, falloff, bands)) else {
            for band in bands {
                falloff.draw(color, origin, reach, *band, pixels);
            }
            return;
        };
        let glow = &mut self.kept[at];
        glow.drawn = self.frame;
        for band in bands {
            lay_kept(&glow.pixels, reach, origin, *band, pixels);
        }
    }

    /// Works it out whole and keeps it, if that pays and there's room: where
    /// it's kept.
    fn keep(
        &mut self,
        key: ShadowKey,
        color: tiny_skia::Color,
        bits: [u32; 4],
        falloff: &Falloff,
        bands: &[Rectangle],
    ) -> Option<usize> {
        let (width, height) = key.pixels;
        let size = width as usize * height as usize;
        let frame = self.frame;
        let area = bands.iter().map(|band| band.area() as usize).sum();
        let same = |laid: &&mut Laid| laid.key == key && laid.color == bits;
        let Some(laid) = self.lately.iter_mut().find(same) else {
            self.lately.push(Laid { key, color: bits, pixels: area, drawn: frame });
            return None;
        };
        laid.pixels = laid.pixels.saturating_add(area);
        laid.drawn = frame;
        if laid.pixels <= size * GLOW_PAYS {
            return None;
        }
        let used = |kept: &[Glow]| -> usize { kept.iter().map(|glow| glow.pixels.len()).sum() };
        if used(&self.kept) + size > GLOW_PIXELS_KEPT {
            self.kept.retain(|glow| glow.drawn + GLOW_RESTS >= frame);
        }
        if used(&self.kept) + size > GLOW_PIXELS_KEPT {
            return None;
        }
        let mut pixels = vec![0; size];
        let whole = Rectangle::with_size(crate::core::Size::new(width as f32, height as f32));
        falloff.draw(
            color,
            (0, 0),
            key.pixels,
            whole,
            &mut tiny_skia::PixmapMut::from_bytes(
                bytemuck::cast_slice_mut(&mut pixels),
                width,
                height,
            )?,
        );
        self.kept.push(Glow { key, color: bits, pixels, drawn: frame });
        self.lately.retain(|laid| !(laid.key == key && laid.color == bits));
        #[cfg(test)]
        {
            self.made += 1;
        }
        Some(self.kept.len() - 1)
    }

    /// A frame ends.
    fn trim(&mut self) {
        self.frame += 1;
        let frame = self.frame;
        self.kept.retain(|glow| glow.drawn + GLOW_GOES >= frame);
        self.lately.retain(|laid| laid.drawn + GLOW_RESTS >= frame);
    }
}

/// Lays the `kept` pixels of a glow, its reach's corner at `origin` and
/// `reach` pixels large, over `band` (whole pixels), source over.
fn lay_kept(
    kept: &[u32],
    reach: (u32, u32),
    origin: (i32, i32),
    band: Rectangle,
    pixels: &mut tiny_skia::PixmapMut<'_>,
) {
    let left = (band.x as i32).max(origin.0).max(0);
    let top = (band.y as i32).max(origin.1).max(0);
    let right = ((band.x + band.width) as i32)
        .min(pixels.width() as i32)
        .min(origin.0 + reach.0 as i32);
    let bottom = ((band.y + band.height) as i32)
        .min(pixels.height() as i32)
        .min(origin.1 + reach.1 as i32);
    if left >= right || top >= bottom {
        return;
    }
    let stride = pixels.width() as usize;
    let frame: &mut [u32] = bytemuck::cast_slice_mut(pixels.data_mut());
    for row in top..bottom {
        let source = &kept[(row - origin.1) as usize * reach.0 as usize..][..reach.0 as usize];
        crate::blit::over_row(
            &source[(left - origin.0) as usize..(right - origin.0) as usize],
            &mut frame[row as usize * stride..][left as usize..right as usize],
        );
    }
}

/// BACKCORD port (patches 11 and 15): where a quad's shadow reaches, if it
/// has one: the quad moved by the shadow's offset and grown by its blur.
/// Drawing takes the shadow inside it; the layer's damage counts it too.
pub(crate) fn shadow_reach(quad: &Quad) -> Option<Rectangle> {
    let shadow = quad.shadow;
    (shadow.color.a > 0.0).then(|| Rectangle {
        x: quad.bounds.x + shadow.offset.x - shadow.blur_radius,
        y: quad.bounds.y + shadow.offset.y - shadow.blur_radius,
        width: quad.bounds.width + shadow.blur_radius * 2.0,
        height: quad.bounds.height + shadow.blur_radius * 2.0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::Vector;

    /// Every pixel of a shadow's reach, worked out one by one as stock iced
    /// does, then laid over a dark ground.
    fn whole_shadow(bounds: Rectangle, radii: [f32; 4], shadow: crate::core::Shadow, size: (u32, u32)) -> Vec<u32> {
        let quad = Quad { bounds, border: crate::core::Border::default(), shadow, ..Quad::default() };
        let reach = shadow_reach(&quad).expect("a shadow");
        let origin = (reach.x.floor(), reach.y.floor());
        let ground = 0xff20_1d1c_u32;
        let mut frame = vec![ground; (size.0 * size.1) as usize];
        let (half_width, half_height) = (bounds.width / 2.0, bounds.height / 2.0);
        let half = tiny_skia::Size::from_wh(half_width, half_height).expect("size");
        for y in 0..size.1 {
            for x in 0..size.0 {
                let (at_x, at_y) = (x as f32, y as f32);
                if at_x < origin.0 || at_y < origin.1 || at_x >= (reach.x + reach.width).ceil() || at_y >= (reach.y + reach.height).ceil() {
                    continue;
                }
                let distance = rounded_box_sdf(
                    Vector::new(
                        at_x - bounds.x - shadow.offset.x - half_width,
                        at_y - bounds.y - shadow.offset.y - half_height,
                    ),
                    half,
                    &radii,
                )
                .max(0.0);
                let alpha = 1.0 - smoothstep(-shadow.blur_radius, shadow.blur_radius, distance);
                let mut color = into_color(shadow.color);
                color.apply_opacity(alpha);
                let pixel = color.to_color_u8().premultiply();
                let pixel = u32::from_le_bytes([pixel.red(), pixel.green(), pixel.blue(), pixel.alpha()]);
                let at = (y * size.0 + x) as usize;
                frame[at] = crate::blit::over(pixel, frame[at]);
            }
        }
        frame
    }

    /// The same drawn by the engine, through its kept slices, in bands.
    fn drawn_shadow(bounds: Rectangle, radii: [f32; 4], shadow: crate::core::Shadow, size: (u32, u32)) -> (Vec<u32>, usize) {
        let mut engine = Engine::new();
        let ground = 0xff20_1d1c_u32;
        let mut frame = vec![ground; (size.0 * size.1) as usize];
        let mut pixmap = tiny_skia::PixmapMut::from_bytes(bytemuck::cast_slice_mut(&mut frame), size.0, size.1).expect("pixmap");
        let quad = Quad {
            bounds,
            border: crate::core::Border { radius: crate::core::border::Radius { top_left: radii[0], top_right: radii[1], bottom_right: radii[2], bottom_left: radii[3] }, ..Default::default() },
            shadow,
            ..Quad::default()
        };
        // A see-through fill: the shadow shows under all of it.
        let background = Background::Color(Color::TRANSPARENT);
        // In two halves, as two damaged regions would draw it.
        let whole = Rectangle::new(crate::core::Point::ORIGIN, Size::new(size.0 as f32, size.1 as f32));
        let top = Rectangle { height: (size.1 / 2) as f32, ..whole };
        let rest = Rectangle { y: top.height, height: whole.height - top.height, ..whole };
        for clip in [top, rest] {
            engine.draw_quad(&quad, &background, Transformation::IDENTITY, &mut pixmap, clip);
        }
        let kept = engine.shadows.shapes.iter().map(|shape| shape.sliced.alphas.len()).sum();
        (frame, kept)
    }

    #[test]
    fn a_quad_scaled_off_whole_pixels_is_put_on_them_edge_by_edge() {
        let at = |x, y, width, height| Rectangle { x, y, width, height };
        // At 1 only whole pixels are taken.
        assert_eq!(whole_pixels(at(10.0, 20.0, 30.0, 40.0), 1.0), Some((10, 20, 30, 40)));
        assert_eq!(whole_pixels(at(10.5, 20.0, 30.0, 40.0), 1.0), None);
        // At 1.1, each edge goes to its nearest pixel's, so two quads that
        // meet still meet.
        let left = at(11.0, 22.0, 27.5, 13.2) * Transformation::scale(1.1);
        let right = at(38.5, 22.0, 20.0, 13.2) * Transformation::scale(1.1);
        let (x, _, width, _) = whole_pixels(left, 1.1).expect("whole");
        let (next, _, _, _) = whole_pixels(right, 1.1).expect("whole");
        assert_eq!((x, x + width), (12, 42));
        assert_eq!(next, x + width);
        // Less than a pixel across rounds to nothing.
        assert_eq!(whole_pixels(at(10.1, 0.0, 0.2, 5.0), 1.25), None);
    }

    #[test]
    fn an_outline_of_no_fill_draws_its_edge_and_leaves_what_it_rounds() {
        let mut engine = Engine::new();
        let ground = 0xff20_1d1c_u32;
        let size = (120, 80);
        let mut frame = vec![ground; (size.0 * size.1) as usize];
        let mut pixmap = tiny_skia::PixmapMut::from_bytes(bytemuck::cast_slice_mut(&mut frame), size.0, size.1).expect("pixmap");
        let quad = Quad {
            bounds: Rectangle { x: 10.0, y: 10.0, width: 100.0, height: 60.0 },
            border: crate::core::Border { color: Color::WHITE, width: 1.0, radius: 8.0.into() },
            ..Quad::default()
        };
        // Clipped to part of it, as a damaged region inside a card is.
        let clip = Rectangle { x: 0.0, y: 20.0, width: 120.0, height: 40.0 };
        engine.draw_quad(&quad, &Background::Color(Color::TRANSPARENT), Transformation::IDENTITY, &mut pixmap, clip);
        let at = |x: u32, y: u32| frame[(y * size.0 + x) as usize];
        assert_eq!(at(60, 40), ground, "inside");
        assert_eq!(at(60, 10), ground, "outside the clip");
        assert_eq!(at(10, 40), 0xffff_ffff, "its left edge");
        assert_eq!(at(109, 40), 0xffff_ffff, "its right edge");
    }

    #[test]
    fn a_large_shadow_drawn_from_its_slices_is_the_shadow_worked_out_whole() {
        let shadow = crate::core::Shadow {
            color: Color { a: 0.5, ..Color::BLACK },
            offset: Vector::new(0.0, 8.0),
            blur_radius: 24.0,
        };
        // A card on whole pixels, and one between them, with uneven corners.
        for (bounds, radii) in [
            (Rectangle::new(crate::core::Point::new(60.0, 50.0), Size::new(600.0, 400.0)), [12.0; 4]),
            (Rectangle::new(crate::core::Point::new(60.3, 49.6), Size::new(580.5, 390.25)), [16.0, 4.0, 0.0, 8.0]),
        ] {
            let size = (720, 520);
            let (drawn, kept) = drawn_shadow(bounds, radii, shadow, size);
            let whole = whole_shadow(bounds, radii, shadow, size);
            let differing = drawn.iter().zip(&whole).filter(|(a, b)| a != b).count();
            assert_eq!(differing, 0, "{bounds:?}: {differing} pixels differ");
            // Its corners and one row and column across, not its reach.
            assert!(kept < 120 * 120, "{kept} pixels kept");
        }
    }

    /// BACKCORD port (patch 39): a glow far wider than what it's round, as a
    /// theme's lights are, is the one worked out whole, and nothing is kept.
    #[test]
    fn a_wide_glow_drawn_as_it_shows_is_the_shadow_worked_out_whole() {
        for (bounds, radii, blur, offset) in [
            (Rectangle::new(crate::core::Point::new(210.38, 190.63), Size::new(42.6, 42.6)), [21.3; 4], 182.0, Vector::ZERO),
            (Rectangle::new(crate::core::Point::new(90.0, 80.0), Size::new(60.0, 40.0)), [20.0, 3.0, 0.0, 11.5], 90.5, Vector::new(3.0, -7.5)),
        ] {
            for alpha in [0.001, 0.004, 0.02, 0.057, 0.123, 0.4, 1.0] {
                let shadow = crate::core::Shadow { color: Color { r: 1.0, g: 0.13, b: 0.08, a: alpha }, offset, blur_radius: blur };
                let size = (460, 430);
                let (drawn, kept) = drawn_shadow(bounds, radii, shadow, size);
                assert_eq!(kept, 0, "kept");
                assert!(drawn == whole_shadow(bounds, radii, shadow, size), "{bounds:?} at {alpha}");
            }
        }
    }

    /// Draws `count` neon glows, each round a face of its own size, as a
    /// frame would, in a colour that's `hue` red.
    /// A wide glow drawn frame after frame, a part of it at a time, is what
    /// it is worked out, and is worked out whole once; one whose colour moves
    /// never is, nor one there's no room for.
    #[test]
    fn a_still_wide_glow_is_kept_once_that_pays() {
        let size = (460_u32, 430_u32);
        let quad = |hue: f32, side: f32| Quad {
            bounds: Rectangle::new(crate::core::Point::new(210.38, 190.63), Size::new(side, side)),
            border: crate::core::Border { radius: (side / 2.0).into(), ..Default::default() },
            shadow: crate::core::Shadow {
                color: Color { r: hue, g: 0.13, b: 0.08, a: 0.4 },
                offset: Vector::new(2.0, -3.0),
                blur_radius: 182.0,
            },
            ..Quad::default()
        };
        let clips = [
            Rectangle::new(crate::core::Point::ORIGIN, Size::new(460.0, 430.0)),
            Rectangle::new(crate::core::Point::new(33.0, 60.0), Size::new(181.0, 97.0)),
        ];
        let frame = |engine: &mut Engine, quads: &[Quad], clip: Rectangle| {
            let mut frame = vec![0xff20_1d1c_u32; (size.0 * size.1) as usize];
            let mut pixmap = tiny_skia::PixmapMut::from_bytes(bytemuck::cast_slice_mut(&mut frame), size.0, size.1).expect("pixmap");
            for quad in quads {
                engine.draw_quad(quad, &Background::Color(Color::TRANSPARENT), Transformation::IDENTITY, &mut pixmap, clip);
            }
            engine.trim(&[], 1.0);
            frame
        };
        for clip in clips {
            let fresh = frame(&mut Engine::new(), &[quad(1.0, 42.6)], clip);
            let mut engine = Engine::new();
            for step in 0..60 {
                assert!(frame(&mut engine, &[quad(1.0, 42.6)], clip) == fresh);
                assert!(step > 2 || engine.glows.made == 0, "too soon");
            }
            assert_eq!(engine.glows.made, 1);
        }
        let mut engine = Engine::new();
        for step in 0..8_u8 {
            let _ = frame(&mut engine, &[quad(f32::from(step) / 8.0, 42.6)], clips[0]);
        }
        assert_eq!(engine.glows.made, 0, "its colour moves");
        let many: Vec<Quad> = (0..5_u8).map(|more| quad(1.0, 40.0 + f32::from(more))).collect();
        for _ in 0..10 {
            let _ = frame(&mut engine, &many, clips[0]);
        }
        let kept: usize = engine.glows.kept.iter().map(|glow| glow.pixels.len()).sum();
        assert!(kept <= GLOW_PIXELS_KEPT);
        assert_eq!(engine.glows.made, engine.glows.kept.len(), "none in use went");
        for _ in 0..=GLOW_GOES {
            engine.trim(&[], 1.0);
        }
        assert!(engine.glows.kept.is_empty(), "it stays past its time");
    }

    fn glows(engine: &mut Engine, count: usize, hue: f32) -> Vec<u32> {
        let size = (120, 120);
        let mut frame = vec![0xff20_1d1c_u32; (size.0 * size.1) as usize];
        let mut pixmap = tiny_skia::PixmapMut::from_bytes(bytemuck::cast_slice_mut(&mut frame), size.0, size.1).expect("pixmap");
        let whole = Rectangle::new(crate::core::Point::ORIGIN, Size::new(size.0 as f32, size.1 as f32));
        for index in 0..count {
            let side = 24.0 + index as f32;
            let quad = Quad {
                bounds: Rectangle::new(crate::core::Point::new(20.0, 20.0), Size::new(side, side)),
                border: crate::core::Border { radius: (side / 2.0).into(), ..Default::default() },
                shadow: crate::core::Shadow {
                    color: Color::from_rgba(hue, 0.23, 0.0, 0.6),
                    offset: Vector::new(0.0, -2.0),
                    blur_radius: 9.0,
                },
                ..Quad::default()
            };
            engine.draw_quad(&quad, &Background::Color(Color::TRANSPARENT), Transformation::IDENTITY, &mut pixmap, whole);
        }
        frame
    }

    /// BACKCORD port (patch 28): more glows than the eight once kept are
    /// each worked out once, not on every frame, and one whose colour moves
    /// is coloured again, not worked out again; the pixels are those a new
    /// engine draws.
    #[test]
    fn glows_are_worked_out_once_whatever_colour_they_take() {
        let mut engine = Engine::new();
        let first = glows(&mut engine, 12, 1.0);
        assert_eq!(engine.shadows.made, (12, 12));
        for _ in 0..5 {
            assert_eq!(glows(&mut engine, 12, 1.0), first);
        }
        assert_eq!(engine.shadows.made, (12, 12), "drawn again as kept");
        for step in 0..20_u8 {
            let hue = f32::from(step) / 25.0;
            assert_eq!(glows(&mut engine, 12, hue), glows(&mut Engine::new(), 12, hue));
        }
        assert_eq!(engine.shadows.made, (12, 12 * 21));
        assert!(engine.shadows.shapes.iter().all(|shape| shape.tints.len() <= TINTS_KEPT));
    }

    /// BACKCORD port (patch 39): coloured several at a time, each pixel is
    /// the one tiny-skia gives.
    #[test]
    fn a_shadow_coloured_at_once_is_the_one_coloured_pixel_by_pixel() {
        let alphas: Vec<f32> = (0..=4096).map(|at| at as f32 / 4096.0).collect();
        let axis = Slices { start: 0, end: 0 };
        let sliced = Sliced { width: alphas.len() as u32, alphas, x: axis, y: axis };
        let mut pixels = Vec::new();
        for step in 0..=60_u8 {
            let part = f32::from(step) / 60.0;
            for color in [
                tiny_skia::Color::from_rgba(part, 1.0 - part, 0.23, 1.0),
                tiny_skia::Color::from_rgba(0.5, part, part * part, part),
                tiny_skia::Color::from_rgba(1.0, 0.0, part, 0.37),
            ] {
                let color = color.expect("a colour");
                sliced.colour(color, &mut pixels);
                for (alpha, &pixel) in sliced.alphas.iter().zip(&pixels) {
                    let mut one = color;
                    one.apply_opacity(*alpha);
                    let one = one.to_color_u8().premultiply();
                    let one = u32::from_le_bytes([one.red(), one.green(), one.blue(), one.alpha()]);
                    assert_eq!(pixel, one, "{alpha} of {color:?}");
                }
            }
        }
    }

    /// BACKCORD port (patch 28): what's kept stays within its room, and the
    /// shadow drawn longest ago goes first.
    #[test]
    fn the_shadows_kept_stay_within_their_room() {
        let mut engine = Engine::new();
        for _ in 0..3 {
            let _ = glows(&mut engine, 90, 1.0);
        }
        assert!(engine.shadows.shapes.len() <= SHADOWS_KEPT);
        assert!(engine.shadows.pixels() <= SHADOW_PIXELS_KEPT);
        let _ = glows(&mut engine, 1, 1.0);
        let made = engine.shadows.made;
        let _ = glows(&mut engine, 1, 1.0);
        assert_eq!(engine.shadows.made, made);
    }

    /// BACKCORD port (patch 28): a region wholly inside an opaque card's
    /// body shows none of its shadow, which isn't worked out for it.
    #[test]
    fn a_shadow_that_shows_nowhere_is_not_worked_out() {
        let mut engine = Engine::new();
        let mut frame = vec![0xff20_1d1c_u32; 200 * 200];
        let mut pixmap = tiny_skia::PixmapMut::from_bytes(bytemuck::cast_slice_mut(&mut frame), 200, 200).expect("pixmap");
        let quad = Quad {
            bounds: Rectangle::new(crate::core::Point::new(20.0, 20.0), Size::new(160.0, 160.0)),
            border: crate::core::Border { radius: 8.0.into(), ..Default::default() },
            shadow: crate::core::Shadow { color: Color::BLACK, offset: Vector::new(0.0, 4.0), blur_radius: 12.0 },
            ..Quad::default()
        };
        let inside = Rectangle::new(crate::core::Point::new(60.0, 60.0), Size::new(80.0, 80.0));
        engine.draw_quad(&quad, &Background::Color(Color::WHITE), Transformation::IDENTITY, &mut pixmap, inside);
        assert_eq!(engine.shadows.made, (0, 0));
        let across = Rectangle { x: 0.0, ..inside };
        engine.draw_quad(&quad, &Background::Color(Color::WHITE), Transformation::IDENTITY, &mut pixmap, across);
        assert_eq!(engine.shadows.made, (1, 1));
    }

    /// BACKCORD port (patch 32): a card with a see-through edge, and one
    /// between pixels, drawn region by region is the card drawn at once, and
    /// a region it's drawn in for takes only that region's pixels.
    #[test]
    fn a_card_drawn_in_parts_is_the_card_drawn_whole() {
        let size = (260, 200);
        let frame_bounds = Rectangle::new(crate::core::Point::ORIGIN, Size::new(260.0, 200.0));
        for (x, y) in [(20.0, 15.0), (20.4, 15.7)] {
            let quad = Quad {
                bounds: Rectangle::new(crate::core::Point::new(x, y), Size::new(210.0, 160.0)),
                border: crate::core::Border {
                    color: Color { a: 0.4, ..Color::WHITE },
                    width: 1.5,
                    radius: 14.0.into(),
                },
                ..Quad::default()
            };
            let draw = |engine: &mut Engine, frame: &mut Vec<u32>, clip| {
                let mut pixmap = tiny_skia::PixmapMut::from_bytes(bytemuck::cast_slice_mut(frame.as_mut_slice()), size.0, size.1).expect("pixmap");
                let background = Background::Color(Color::from_rgba(0.2, 0.3, 0.4, 0.8));
                engine.draw_quad(&quad, &background, Transformation::IDENTITY, &mut pixmap, clip);
            };
            let ground = vec![0xff20_1d1c_u32; (size.0 * size.1) as usize];
            let mut engine = Engine::new();
            let mut whole = ground.clone();
            draw(&mut engine, &mut whole, frame_bounds);
            assert_eq!(engine.scratch.capacity(), 0, "within the clip, straight onto the frame");

            let mut parts = ground.clone();
            for column in 0..13_u8 {
                for row in 0..10_u8 {
                    let clip = Rectangle::new(
                        crate::core::Point::new(f32::from(column) * 20.0, f32::from(row) * 20.0),
                        Size::new(20.0, 20.0),
                    );
                    draw(&mut engine, &mut parts, clip);
                    assert!(engine.scratch.len() <= 400, "{} pixels", engine.scratch.len());
                }
            }
            // The path is cut where its part ends, which may round a round
            // corner's edge pixel by a sample the other way.
            let apart: Vec<u8> = parts
                .iter()
                .zip(&whole)
                .filter_map(|(a, b)| {
                    a.to_le_bytes().into_iter().zip(b.to_le_bytes()).map(|(a, b)| a.abs_diff(b)).max()
                })
                .filter(|apart| *apart > 2)
                .collect();
            assert!(apart.len() < 200, "{} pixels differ at {x}, {y}", apart.len());
            assert!(apart.iter().all(|apart| *apart <= 48), "{apart:?} at {x}, {y}");
            assert_ne!(whole, ground);
        }
    }

    #[test]
    fn a_small_shadow_is_kept_whole_and_drawn_the_same() {
        let shadow = crate::core::Shadow {
            color: Color { a: 0.35, ..Color::BLACK },
            offset: Vector::new(0.0, 2.0),
            blur_radius: 10.0,
        };
        let bounds = Rectangle::new(crate::core::Point::new(20.0, 20.0), Size::new(30.0, 20.0));
        let (drawn, _) = drawn_shadow(bounds, [8.0; 4], shadow, (80, 70));
        assert_eq!(drawn, whole_shadow(bounds, [8.0; 4], shadow, (80, 70)));
    }
}
