# Installing

```sh
mkdir -p data library
podman run -d --name tankobon -p 127.0.0.1:4567:4567 \
  -v ./data:/data -v ./library:/library ghcr.io/alneb/tankobon:latest
```

Docker takes the same command. The image has everything: the server, Java for extensions, and Prepare's programs.

It runs as user 1000, who must be able to write to both folders; `--user` changes that. With rootless podman, add
`--userns=keep-id:uid=1000,gid=1000`. The root file system can be read-only (`--read-only`), with a writable `/tmp`.

| Path | Holds |
|---|---|
| `/data` | the index (`tankobon.db`), extensions, caches |
| `/library` | the series ([The library on disk](LAYOUT.md)). Back this up first |
| `/raw` | optional, read-only: raw volumes for [Prepare](PREPARE.md) |

## Signing in

As started above there is none: whoever reaches the address can do everything. Behind a proxy that signs people in, give the
command yourself ([Signing in](AUTH.md)):

```sh
podman run … ghcr.io/alneb/tankobon:latest \
  serve --listen 0.0.0.0:4567 --auth proxy --trusted-proxy 10.0.0.2/32
```

## Settings

| Option | Variable | |
|---|---|---|
| `--listen` | | address and port; `127.0.0.1:4567` unless given, `0.0.0.0:4567` in the image |
| `--data` | `TANKOBON_DATA` | the data folder |
| `--library` | `TANKOBON_LIBRARY` | the library folder |
| `--raw` | `TANKOBON_RAW` | raw volumes for Prepare |
| `--bridge`, `--java` | `TANKOBON_BRIDGE`, `TANKOBON_JAVA` | the extension helper and its Java; set in the image |
| `--flaresolverr` | `TANKOBON_FLARESOLVERR` | a FlareSolverr, for sites behind Cloudflare |
| | `TANKOBON_EXTENSION_REPOS` | extension repositories to start with: `index.pb` addresses, separated by commas |
| | `TANKOBON_IGNORE` | folders in the library that are not series, separated by commas |
| | `TANKOBON_IMPORT_FROM` | a folder of backups; the newest is imported at the first start ([Importing](IMPORT.md)) |
| `--auth` and its options | | [Signing in](AUTH.md) |

## Updating

Pull the image and start the container again. `:latest` follows the main branch once its checks pass; `:sha-…` names one build.
The index moves to a new version by itself.

`tankobon health` asks a running server whether it answers. The image's health check uses it.
