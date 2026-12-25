{
  description = "signal-guilds: Discord-style client on top of Signal groups";

  # Pinned to the same nixpkgs rev as the system flake so store paths are shared.
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/4100e830e085863741bc69b156ec4ccd53ab5be0";

  outputs = { self, nixpkgs }:
    let
      systems = [ "aarch64-darwin" "x86_64-darwin" "x86_64-linux" "aarch64-linux" ];
      forAll = f: nixpkgs.lib.genAttrs systems (s: f (import nixpkgs { system = s; config.allowUnfree = true; }));

      # Host tools for ./dev and the build scripts. scripts/env.sh builds
      # `.#dev-tools` once (cached in .tools/) and puts its bin/ on PATH, so
      # nobody needs a `nix develop` shell. No compiler here on purpose: Rust
      # comes from rustup (it needs the Android/iOS cross targets), C from
      # Apple's toolchain or the NDK.
      devTools = pkgs: with pkgs; [
        cmake protobuf   # libsignal (presage) and RingRTC: BoringSSL's build, prost-build
        cargo-nextest    # ./dev test-all
        watchexec        # ./dev watch
        # RingRTC's WebRTC fetch wants GNU realpath under its Homebrew name.
        # Only that one binary: all of coreutils would shadow macOS's own.
        (writeShellScriptBin "grealpath" ''exec ${coreutils}/bin/realpath "$@"'')
      ];

      # Signal's servers stop taking clients a few months old: this nixpkgs's
      # signal-cli (0.14.2, May 2026) had group creation refused with a bare
      # 400 by December. So the release itself, kept current by hand.
      signalCli = pkgs: pkgs.signal-cli.overrideAttrs (old: rec {
        version = "0.14.11";
        src = pkgs.fetchurl {
          url = "https://github.com/AsamK/signal-cli/releases/download/v${version}/signal-cli-${version}.tar.gz";
          hash = "sha256-hlPF6ytsp7p1YaGYFCtVNLeqCCRg5AgK+ilolI2WnHc=";
        };
      });
    in {
      packages = forAll (pkgs: {
        dev-tools = pkgs.buildEnv { name = "sigcord-dev-tools"; paths = devTools pkgs; };
        # A JDK >= 21 for third_party/ringrtc-android/build.sh (libwebrtc.jar
        # is Java 21 bytecode). Kept off PATH: Flutter's Gradle has its own.
        ringrtc-jdk = pkgs.jdk25;
        # ./dev bot (scripts/bot.sh): signal-cli for the developer bot's
        # linked device on this Mac, qrencode for its pairing code, jq for
        # signal-cli's JSON, shellcheck for scripts/bot-test.sh. Kept off
        # PATH too: bot.sh puts it first only for itself. signal-cli is the
        # release above (signalCli).
        bot-tools = pkgs.buildEnv {
          name = "sigcord-bot-tools";
          paths = [ (signalCli pkgs) ] ++ (with pkgs; [ qrencode jq shellcheck ]);
        };
        # ./dev web (scripts/web.py): wasm-opt, node for the tests, and the
        # fonts a page brings, as GPUI sees none of the browser's (IBM Plex,
        # OFL-1.1). Kept off PATH too.
        web-tools = pkgs.buildEnv {
          name = "sigcord-web-tools";
          paths = [ pkgs.binaryen pkgs.nodejs (pkgs.ibm-plex.override { families = [ "sans" "mono" ]; }) ];
        };
      });

      devShells = forAll (pkgs: {
        # NoCC: a compiler shell would set SDKROOT, DEVELOPER_DIR (a Nix
        # Apple SDK that garbage collection later deletes), CC, LD=ld and
        # NIX_LDFLAGS, which break xcrun, cargo's C builds and Xcode's link.
        default = pkgs.mkShellNoCC {
          packages = devTools pkgs ++ [ (signalCli pkgs) ] ++ (with pkgs; [
            pkg-config sqlite
            cocoapods    # Flutter iOS plugins
            qrencode
          ]);
          shellHook = ''
            export PROTOC=${pkgs.protobuf}/bin/protoc
            export CMAKE_POLICY_VERSION_MINIMUM=3.5
          '';
        };
      });
    };
}
