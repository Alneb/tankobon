# Signing in

tankobon has no accounts. A reverse proxy signs people in and tells tankobon who is asking.

## Without a proxy (`--auth none`, the default)
Whoever reaches the address may do everything. Keep it on `127.0.0.1`, or put a sign-in in front of it that lets in only you.

## Behind a proxy (`--auth proxy`)
The proxy (Authelia, Authentik, porter…) sends `Remote-User` and `Remote-Groups` (comma separated) with every request.

```sh
tankobon serve --auth proxy --trusted-proxy 172.18.0.1 --full-group tankobon --read-group tankobon-guest
```

- `--trusted-proxy` (repeatable, required): the address or range the proxy connects from. The headers from anywhere else are refused.
- `--full-group` (repeatable, default `tankobon`): may do everything.
- `--read-group` (repeatable, default `tankobon-guest`): may look through the library and read. Who is in both has full access.
- In neither: 403. Nobody signed in: 401.

The proxy must overwrite both headers, also with nothing in them when nobody is signed in, so that a visitor cannot send their own.

## Reading only
- Library, Updates, a series, its chapters, and downloading a chapter's file. The list is `may_read` in `auth.rs`; every other
  address of the API is refused, so a new one starts out closed.
- Where they are in a chapter stays in their browser. The owner's read marks, bookmarks and history are not sent to them.
- Suwayomi's API is open to them for the library and reading, so Mihon works. How far you are, your bookmarks, a source's
  settings and every change stay closed: the app keeps their own place itself.
- Reading an online chapter that is not downloaded starts the extension helper, as for the owner.

## Open to everyone
`/health`, and `/s/` for guest links ([API](API.md)): let `/s/` through without signing in, and nothing else.

## Other sites
A request that changes something and that a browser marks as coming from another site (`Sec-Fetch-Site: cross-site`) is refused.
