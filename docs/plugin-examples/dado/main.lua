backcord.command("dado", "Tira un dado: /dado o /dado 20", function(args, ctx)
  local faces = tonumber(ctx.words[1]) or 6
  if faces < 2 then faces = 6 end
  ctx.reply("🎲 " .. math.random(1, faces) .. " (d" .. faces .. ")")
end)
