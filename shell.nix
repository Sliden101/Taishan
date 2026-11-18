{ pkgs ? import <nixpkgs> { } }:
let
  libs = with pkgs; [ libxkbcommon wayland vulkan-loader binaryen brotli ];
in
pkgs.mkShell {
  packages = libs;
  LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath libs;
}
