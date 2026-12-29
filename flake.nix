{
  description = "Rust project";

  inputs = {
    nixpkgs.url = "github:nixos/nixpkgs/nixos-unstable";

    flake-parts.follows = "lautaro/flake-parts";

    lautaro = {
      url = "github:jargenn/nix-devshell";
      inputs.nixpkgs.follows = "nixpkgs";
    };

    crane.url = "github:ipetkov/crane";

    advisory-db = {
      url = "github:rustsec/advisory-db";
      flake = false;
    };
  };

  outputs =
    inputs@{
      flake-parts,
      lautaro,
      crane,
      advisory-db,
      ...
    }:
    flake-parts.lib.mkFlake { inherit inputs; } {

      systems = [
        "x86_64-linux"
        "aarch64-linux"
        "x86_64-darwin"
        "aarch64-darwin"
      ];

      imports = with lautaro.flakeModules; [
        base
        rust
      ];

      perSystem =
        { pkgs, config, ... }:
        let
          craneLib = crane.mkLib pkgs;

          staticFilter = path: _type: builtins.match ".*/static(/.*)?$" path != null;
          assetsFilter = path: _type: builtins.match ".*/src/server/assets(/.*)?$" path != null;
          src = pkgs.lib.cleanSourceWith {
            src = ./.;
            filter =
              path: type:
              (staticFilter path type)
              || (assetsFilter path type)
              || (craneLib.filterCargoSources path type);
          };

          commonArgs = {
            inherit src;
            strictDeps = true;
            CARGO_INCREMENTAL = "0";
          }
          // pkgs.lib.optionalAttrs pkgs.stdenv.hostPlatform.isLinux {
            nativeBuildInputs = [ pkgs.mold ];
            CARGO_BUILD_RUSTFLAGS = "-C link-arg=-fuse-ld=mold";
          };

          # Release dependencies (used by package)
          cargoArtifacts = craneLib.buildDepsOnly (
            commonArgs
            // {
              doCheck = false;
              cargoCheckExtraArgs = "--all-targets";
            }
          );

          # Dev/test dependencies (no LTO, opt-level = 0; used by nextest, clippy, doc)
          cargoTestArtifacts = craneLib.buildDepsOnly (
            commonArgs
            // {
              pnameSuffix = "-test-deps";
              CARGO_PROFILE = "";
            }
          );

          package = craneLib.buildPackage (
            commonArgs
            // {
              inherit cargoArtifacts;
              doCheck = false;
              passthru.testDeps = cargoTestArtifacts;
              meta.mainProgram = "gulfi";
            }
          );

          staticPackage =
            let
              pkgsStatic = pkgs.pkgsStatic;
              craneLibStatic = crane.mkLib pkgsStatic;
              staticArgs = {
                inherit src;
                strictDeps = true;
                CARGO_INCREMENTAL = "0";
                CARGO_BUILD_TARGET = pkgsStatic.stdenv.hostPlatform.rust.rustcTarget;
                CARGO_BUILD_RUSTFLAGS = "-C target-feature=+crt-static";
              };
              staticArtifacts = craneLibStatic.buildDepsOnly (
                staticArgs
                // {
                  doCheck = false;
                  cargoCheckCommand = "true";
                }
              );
            in
            craneLibStatic.buildPackage (
              staticArgs
              // {
                cargoArtifacts = staticArtifacts;
                doCheck = false;
                meta.mainProgram = "gulfi";
              }
            );
        in
        {
          packages = {
            default = package;
          }
          // pkgs.lib.optionalAttrs pkgs.stdenv.hostPlatform.isLinux {
            static = staticPackage;
          };

          checks = {
            inherit package;

            fmt = craneLib.cargoFmt {
              inherit src;
            };

            clippy = craneLib.cargoClippy (
              commonArgs
              // {
                cargoArtifacts = cargoTestArtifacts;
                CARGO_PROFILE = "";
                doInstallCargoArtifacts = false;
                cargoClippyExtraArgs = "--all-targets -- --deny warnings";
              }
            );

            doc = craneLib.cargoDoc (
              commonArgs
              // {
                cargoArtifacts = cargoTestArtifacts;
                CARGO_PROFILE = "";
                doInstallCargoArtifacts = false;
                env.RUSTDOCFLAGS = "--deny warnings";
              }
            );

            nextest = craneLib.cargoNextest (
              commonArgs
              // {
                cargoArtifacts = cargoTestArtifacts;
                CARGO_PROFILE = "";
                doInstallCargoArtifacts = false;
              }
            );

            audit = craneLib.cargoAudit {
              inherit src advisory-db;
            };

            deny = craneLib.cargoDeny {
              inherit src;
            };
          };

          devShells.default = pkgs.mkShell {
            inputsFrom = with config.devShells; [
              base
              rust
            ];

            packages =
              with pkgs;
              [
                cargo-expand
                pnpm
                nodejs_24
                cargo-nextest
                cargo-audit
                cargo-deny
                cargo-edit
                cargo-watch
                cargo-machete
                cargo-msrv
                cargo-outdated
                hyperfine
                sccache
              ]
              ++ pkgs.lib.optionals pkgs.stdenv.hostPlatform.isLinux [
                pkgs.pkgsCross.musl64.stdenv.cc
              ];

            shellHook = ''
              export CARGO_HOME="$PWD/.cargo"
              if [ -d "$PWD/.git" ] && [ -d "$PWD/.githooks" ]; then
                git config core.hooksPath .githooks
              fi
            ''
            + pkgs.lib.optionalString pkgs.stdenv.hostPlatform.isLinux ''
              export CC_x86_64_unknown_linux_musl="${pkgs.pkgsCross.musl64.stdenv.cc}/bin/x86_64-unknown-linux-musl-cc"
              export CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER="${pkgs.pkgsCross.musl64.stdenv.cc}/bin/x86_64-unknown-linux-musl-cc"
              export CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_RUSTFLAGS="-C target-feature=+crt-static"
            '';
          };
        };

      flake = {
        nixosModules = rec {
          gulfi = import ./nix/module.nix inputs.self;
          default = gulfi;
        };
      };
    };
}
