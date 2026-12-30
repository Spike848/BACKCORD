# BACKCORD's Discord-only build, as the releases ship it, for the flake at the
# repository's root. `pkgs` carries rust-overlay, for the pinned toolchain.
# `commit` and `date` name what it's built from, which its build script can't
# ask Git for in the sandbox, and `release` makes it call itself a stable
# release or a nightly instead of a development build (src/build_info.rs).
# `features` are Cargo's. `keepLibraries` compiles the libraries in a step of
# their own, which Nix keeps while they stay the same: see `libraries` below
# and docs/packaging.md. Off, everything compiles in one step.
{ pkgs, commit ? "", date ? "", release ? false, features ? [ "desktop" "discord" ], keepLibraries ? false }:
let
  inherit (pkgs) lib;
  native = import ./native.nix { inherit pkgs; };
  toolchain = pkgs.rust-bin.fromRustupToolchainFile ../rust-toolchain.toml;
  rustPlatform = pkgs.makeRustPlatform { cargo = toolchain; rustc = toolchain; };
  id = "io.github.spike848.BACKCORD";
  inherit ((lib.importTOML ../Cargo.toml).package) version;
  # One crate per Git repository and commit; update a hash with the commit.
  outputHashes = {
    "const_panic-0.2.15" = "sha256-zEmo8lKncnNhn2LL5aRT95AZD/LqjmNcRg2qTKXLcic=";
    "matrix-rtc-bridge-0.4.0-rc.1" = "sha256-Zm+5xARhyrix22Ihz2fesWkwg21FaT/eqi240eT1lnQ=";
    "matrix-sdk-0.19.1" = "sha256-MzEIaDxJVssAiTd2r7qRSdkZvD+IYpC71shuJU5TATE=";
  };
  # What compiles a library, alike in both steps: a difference here would have
  # Cargo compile them all again.
  building = {
    buildNoDefaultFeatures = true;
    buildFeatures = features;
    nativeBuildInputs = with pkgs; [
      pkg-config cmake llvmPackages_21.clang llvmPackages_21.llvm protobuf
      # Assembles x264's x86-64 code (vendor/x264-src).
      nasm
      makeWrapper rustPlatform.bindgenHook
    ];
    buildInputs = native.libraries;
    # cmake is for crates' build scripts, not a configure step of its own.
    dontUseCmakeConfigure = true;
    # The tests need a display and the fake Discord server.
    doCheck = false;
  };
  environment = {
    CC = "clang";
    CXX = "clang++";
    PROTOC = "${pkgs.protobuf}/bin/protoc";
    LK_CUSTOM_WEBRTC = "${native.webrtc}";
  };
  # A manifest or lock file without BACKCORD's version, which every release
  # changes and no library reads.
  unversioned = path: builtins.replaceStrings
    [ "name = \"backcord\"\nversion = \"${version}\"" ]
    [ "name = \"backcord\"\nversion = \"0.0.0\"" ]
    (builtins.readFile path);
  # The target folder of a build of empty crates in place of this
  # repository's: every library they ask for, those of vendor/ among them, and
  # nothing of BACKCORD's own. It changes with the libraries, their features,
  # the profile and the tools, not with BACKCORD's code or version.
  libraries = rustPlatform.buildRustPackage (building // {
    pname = "backcord-libraries";
    version = "0.0.0";
    src = lib.fileset.toSource {
      root = ../.;
      fileset = lib.fileset.unions [
        # The window's build script reads twemoji; no library does.
        (lib.fileset.difference ../vendor ../vendor/twemoji)
        ../crates/backcord-core/Cargo.toml ../crates/backcord-discord/Cargo.toml
        ../crates/backcord-iced/Cargo.toml ../crates/backcord-iced-kit/Cargo.toml
        ../testing/hosts/Cargo.toml
      ];
    };
    cargoLock = { lockFileContents = unversioned ../Cargo.lock; inherit outputHashes; };
    env = environment;
    prePatch = ''
      cp ${builtins.toFile "backcord-Cargo.toml" (unversioned ../Cargo.toml)} Cargo.toml
      cp ${builtins.toFile "backcord-Cargo.lock" (unversioned ../Cargo.lock)} Cargo.lock
      chmod u+w Cargo.toml Cargo.lock
      mkdir -p src crates/backcord-discord/src/bin
      # With build scripts, so the libraries those use are compiled too.
      for file in build.rs src/main.rs crates/backcord-{core,iced}/build.rs \
        crates/backcord-discord/src/bin/backcord-{discord,game-detection}-probe.rs \
        testing/{tray,record}_host.rs; do
        mkdir -p "$(dirname "$file")"
        echo 'fn main() {}' > "$file"
      done
      for crate in core discord iced iced-kit; do
        mkdir -p "crates/backcord-$crate/src"
        touch "crates/backcord-$crate/src/lib.rs"
      done
    '';
    # Packed, with the times Cargo compares, and without what the empty crates
    # made: the program's own step must compile its crates itself.
    installPhase = ''
      runHook preInstall
      find target -depth \( -name 'backcord*' -o -name 'libbackcord*' -o -name 'BACKCORD*' \) -exec rm -rf {} +
      mkdir -p "$out"
      tar -cf - target | ${lib.getExe' pkgs.zstd "zstd"} -q -T0 -3 -o "$out/target.tar.zst"
      runHook postInstall
    '';
    dontFixup = true;
  });
in
rustPlatform.buildRustPackage (building // {
  pname = "backcord";
  inherit version;
  # Only what the build reads, so a change to the docs or tests rebuilds nothing.
  src = lib.fileset.toSource {
    root = ../.;
    fileset = lib.fileset.unions [
      ../Cargo.toml ../Cargo.lock ../build.rs ../src ../crates ../vendor ../packaging
      # A workspace member, which cargo reads even though the build leaves it out.
      ../testing/hosts/Cargo.toml ../testing/tray_host.rs ../testing/record_host.rs
    ];
  };
  cargoLock = { lockFile = ../Cargo.lock; inherit outputHashes; };
  env = environment
  // lib.optionalAttrs (commit != "") { BACKCORD_COMMIT = commit; }
  // lib.optionalAttrs (date != "") { BACKCORD_COMMIT_DATE = date; }
  // lib.optionalAttrs release { BACKCORD_RELEASE = "1"; };
  # buildRustPackage turns off the release profile's strip and leaves it to
  # stdenv, which strips only debug info unless told otherwise; the symbol
  # tables were 55 MB of the binary.
  stripAllList = [ "bin" ];
  postInstall = ''
    install -Dm644 packaging/icon.svg "$out/share/icons/hicolor/scalable/apps/${id}.svg"
    install -Dm644 packaging/linux/${id}.desktop -t "$out/share/applications"
    install -Dm644 packaging/linux/${id}.metainfo.xml -t "$out/share/metainfo"
    # The GPU, audio and screen capture libraries are loaded at runtime, and
    # NixOS keeps the GPU driver's in /run/opengl-driver.
    wrapProgram "$out/bin/BACKCORD" \
      --prefix LD_LIBRARY_PATH : ${lib.makeLibraryPath native.runtimeLibraries} \
      --suffix LD_LIBRARY_PATH : /run/opengl-driver/lib
    # The lower-case name the desktop entry and the docs run it by.
    ln -s BACKCORD "$out/bin/backcord"
  '';
  meta = {
    description = "Native Discord client that stays light on memory";
    homepage = "https://github.com/Spike848/BACKCORD";
    license = lib.licenses.unlicense;
    mainProgram = "BACKCORD";
    platforms = [ "x86_64-linux" ];
  };
} // lib.optionalAttrs keepLibraries {
  preBuild = ''
    ${lib.getExe' pkgs.zstd "zstd"} -dc ${libraries}/target.tar.zst | tar -xf -
  '';
})
