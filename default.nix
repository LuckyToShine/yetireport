# nix-build      -> ./result/bin/yetireport
# nix-shell      -> cargo build / cargo run
{ pkgs ? import <nixpkgs> { } }:

let
  inherit (pkgs) lib;
  # winit and the GPU renderer load these with dlopen at runtime.
  runtimeLibs = with pkgs; [ libxkbcommon wayland libGL libx11 libxcursor libxi libxrandr ];
  # What the reports and the information page run. konsole, doas, nixos-rebuild and
  # systemctl come from the system itself.
  runtimeTools = with pkgs; [ coreutils pciutils xdg-utils ];
in
pkgs.rustPlatform.buildRustPackage {
  pname = "yetireport";
  version = "2.0.0";

  src = lib.fileset.toSource {
    root = ./.;
    fileset = lib.fileset.unions [
      ./Cargo.toml
      ./Cargo.lock
      ./build.rs
      ./src
      ./ui
      ./lang
      ./usr/share/applications/yetireport.desktop
      ./usr/share/icons/hicolor/scalable/apps/yetireport.svg
    ];
  };
  cargoLock.lockFile = ./Cargo.lock;

  nativeBuildInputs = with pkgs; [ pkg-config makeWrapper ];
  buildInputs = with pkgs; [ fontconfig ];

  postInstall = ''
    cp -r usr/share $out/
    wrapProgram $out/bin/yetireport \
      --prefix LD_LIBRARY_PATH : ${lib.makeLibraryPath runtimeLibs} \
      --suffix PATH : ${lib.makeBinPath runtimeTools}
  '';

  shellHook = ''
    export LD_LIBRARY_PATH=${lib.makeLibraryPath runtimeLibs}''${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}
  '';

  meta = {
    description = "Informes del sistema de Yeti Linux";
    homepage = "https://github.com/LuckyToShine/yetireport";
    license = lib.licenses.gpl3Plus;
    mainProgram = "yetireport";
    platforms = lib.platforms.linux;
  };
}
