# Steam relay

A Cloudflare Worker that lets CS Clipper ask Steam for new matches without each player making a Steam Web API key. It holds one key, takes the SteamID, match history code and last share code from the app, passes them to `GetNextMatchSharingCode`, and returns Steam's answer unchanged. It keeps and logs nothing.

`GET /v1/next-code?steamid=…&steamidkey=…&knowncode=…` answers like the Steam call. `GET /health` answers `{"ok":true}`.

## Deploying

The live worker is `https://csclipper-steam.serifogluozcan.workers.dev`, and the app uses that address unless `CS2CLIP_STEAM_RELAY` (at build or run time) names another. Until the worker has its `STEAM_API_KEY` secret, `/v1/next-code` answers 503 and the app says to try again later.

The worker can be deployed from the Cloudflare dashboard, with `STEAM_API_KEY` added there under Settings > Variables and Secrets. The `relay` workflow can deploy it too, on every change under `relay/`, once the repository has these secrets; without `CLOUDFLARE_API_TOKEN` it skips, and without `STEAM_API_KEY` it leaves the key set in the dashboard alone:

- `CLOUDFLARE_API_TOKEN`: a Cloudflare API token made from the "Edit Cloudflare Workers" template
- `CLOUDFLARE_ACCOUNT_ID`: shown on the Workers page of the Cloudflare dashboard
- `STEAM_API_KEY`: a key from <https://steamcommunity.com/dev/apikey>

To point release builds at another worker, set the repository variable `STEAM_RELAY_URL`.
