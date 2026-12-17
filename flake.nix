{
  description = "gulfi flake";

  inputs = {
    nixpkgs.url = "github:nixos/nixpkgs/nixos-26.05";

    flake-parts.follows = "tanko/flake-parts";

    tanko = {
      url = "github:TankoSW/nix-devshell";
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
      tanko,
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

      imports = with tanko.flakeModules; [
        base
        rust
      ];

      perSystem =
        { pkgs, config, ... }:
        let
          craneLib = crane.mkLib pkgs;

          src = pkgs.lib.fileset.toSource {
            root = ./.;
            fileset = pkgs.lib.fileset.unions [
              (craneLib.fileset.commonCargoSources ./.)
              # (pkgs.lib.fileset.maybeMissing ./migrations)
              # (pkgs.lib.fileset.maybeMissing ./crates/http/templates)
              # (pkgs.lib.fileset.maybeMissing ./.sqlx)
            ];
          };

          commonArgs = {
            inherit src;
            cargoExtraArgs = "--package oz --bin oz";
            strictDeps = true;
            env.SQLX_OFFLINE = true;
            nativeBuildInputs = [ pkgs.cacert ];
            env.NIX_SSL_CERT_FILE = "${pkgs.cacert}/etc/ssl/certs/ca-bundle.crt";
          };

          stableWorkspacePackage =
            (builtins.removeAttrs
              (builtins.fromTOML (builtins.readFile ./Cargo.toml)).workspace.package
              [ "version" ])
            // {
              version = "0.0.0";
            };

          stableWorkspacePackageToml = (pkgs.formats.toml { }).generate "workspace-package.toml" {
            workspace.package = stableWorkspacePackage;
          };

          dependencyDummySrc = craneLib.mkDummySrc (
            commonArgs
            // {
              # Workspace package versions don't change the external dependency
              # graph. Drop the version from Crane's dummy manifests and insert
              # a stable value so release bumps can reuse the dependency build.
              cleanCargoTomlFilter = path:
                craneLib.filters.cargoTomlDefault path
                && path != [ "workspace" "package" ];
              extraDummyScript = ''
                chmod u+w "$out/Cargo.toml"
                cat ${stableWorkspacePackageToml} >> "$out/Cargo.toml"
              '';
            }
          );

          cargoArtifacts = craneLib.buildDepsOnly (
            builtins.removeAttrs commonArgs [ "src" ]
            // {
              dummySrc = dependencyDummySrc;
              pname = "oz";
              version = "0.0.0";
            }
          );

          app = craneLib.buildPackage (
            commonArgs
            // {
              inherit cargoArtifacts;
              doCheck = false;
            }
          );

          # imageRoot = pkgs.runCommand "image-root" { } ''
          #   mkdir -p $out/bin
          #   mkdir -p $out/configuration
          #   ln -s ${app}/bin/oz $out/bin/oz
          #   cp -r ${./configuration}/. $out/configuration/
          # '';

          # dockerImage = pkgs.dockerTools.buildImage {
          #   name = "oz";
          #   tag = "latest";

          #   copyToRoot = imageRoot;

          #   config = {
          #     Cmd = [
          #       "/bin/oz"
          #       "serve"
          #     ];
          #     WorkingDir = "/";
          #     Env = [
          #       "APP_ENV=prod"
          #     ];
          #   };
          # };

          docInputs = [
            pkgs.mdbook
            pkgs.mdbook-mermaid
            pkgs.tbls
            pkgs.pnpm
            pkgs.pgweb
          ];

        in
        {
          packages = {
            default = app;
            dependencies = cargoArtifacts;
            # docker = dockerImage;
          };

          checks = {
            package = app;

            machete =
              pkgs.runCommand "cargo-machete"
                {
                  inherit src;
                  nativeBuildInputs = [ pkgs.cargo-machete ];
                }
                ''
                  cd $src
                  cargo-machete
                  touch $out
                '';

            audit = craneLib.cargoAudit {
              inherit src advisory-db;
              cargoAuditExtraArgs = "--ignore yanked --ignore RUSTSEC-2026-0235";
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
                cargo-nextest
                cargo-llvm-cov
                cargo-semver-checks
                cargo-audit
                cargo-machete
                cargo-deny
                cargo-insta
                just
                rust-analyzer
                glib
                libsecret
                pnpm
                sccache
              ]
              ++ docInputs;

            RUST_BACKTRACE = 1;
            RUST_LOG = "debug";

            shellHook = ''
              export RUSTC_WRAPPER="${pkgs.sccache}/bin/sccache"
            '';
          };

        };
    };
}
