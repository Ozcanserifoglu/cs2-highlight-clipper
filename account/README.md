# CS Clipper accounts

A Cloudflare Worker that signs players in with a code sent by e-mail and keeps their settings, so CS Clipper remembers them after it closes. It is separate from the Steam relay in `relay/`, which keeps nothing.

## Requests

Bodies are JSON. Requests marked with a lock need `Authorization: Bearer <token>`, and answer 401 `signed_out` without a good one. Errors look like `{"error":"wrong_code"}`.

| Request | Body | Answer | Errors |
|---|---|---|---|
| `GET /health` | | `{ok:true}` | |
| `POST /v1/code` | `{email}` | `{ok:true}` | 400 `bad_email`, 429 `too_soon`, 429 `too_many`, 429 `network_full`, 502 `mail_failed`, 503 `mail_full` |
| `POST /v1/login` | `{email, code, news}` | `{token, email, news, revision, settings}` | 401 `wrong_code`, 429 `too_many` |
| `GET /v1/settings` 🔒 | | `{revision, settings, news}` | 500 `settings_unreadable` |
| `PUT /v1/settings` 🔒 | `{settings}` | `{revision}` | 400 `bad_request`, 413 `too_large` |
| `PUT /v1/news` 🔒 | `{news}` | `{news}` | 400 `bad_request` |
| `POST /v1/logout` 🔒 | | `{ok:true}` | |
| `DELETE /v1/account` 🔒 | | `{ok:true}` | |

An unknown path answers 404 `not_found`, and a body that is not a JSON object 400 `bad_request`.

- A code has six digits, works once and for 10 minutes, and ends after five wrong tries. Only the newest code of an address works.
- An address gets one code a minute and five an hour.
- One network gets 20 codes a day, so that nobody can use up the day's mail for everybody, and can ask for codes and try to sign in 20 times a minute. A network is an IPv4 address, or the first half (/64) of an IPv6 address.
- `/v1/code` answers the same whether or not the address has an account.
- `settings` is a JSON object of up to 32 KiB that the worker does not look into, or `null` when nothing is saved. `revision` starts at 0 and goes up by one with every save.
- `news: true` agrees to news by e-mail. Signing in with `news: false` does not take back an earlier yes; `PUT /v1/news` does.

## What is stored

| Table | What is in it |
|---|---|
| `users` | the e-mail address, when the account was made, and when and to which text the player agreed to news |
| `codes` | the address, a keyed hash of the code, when it was sent and how often it was tried |
| `sends` | for every code sent, when, and a keyed hash of the network that asked for it. The network address itself is not stored |
| `sessions` | a hash of the token, and when it was made and last used |
| `settings` | the settings, encrypted with `SETTINGS_KEY` for that one player |

Every hour the worker drops codes older than an hour and network hashes older than a day.

Deleting an account removes all its rows at once. Network hashes do not say whose they are, so they stay until their day is over. Cloudflare can still restore the database to an earlier moment for a few days. Addresses, codes, tokens and settings are never logged.

## Testing

Needs Node 22. The tests run the real worker on a local database and send no mail.

```
npm ci
npm test
```

## Deploying

The first time:

1. Make a [Resend](https://resend.com) account and verify `csclipper.com` there. Codes come from `account@csclipper.com`.
2. Make the database and put its id in `wrangler.toml`. The `eu` choice cannot be changed later: `npx wrangler d1 create csclipper-account --jurisdiction eu`
3. Add these repository secrets:
   - `CLOUDFLARE_API_TOKEN`: the token the `relay` workflow uses, with "D1: Edit" added to it. Its zone part must cover `csclipper.com`, for the worker's own address
   - `CLOUDFLARE_ACCOUNT_ID`: shown on the Workers page of the Cloudflare dashboard
   - `RESEND_API_KEY`: a key that may only send mail
   - `CODE_KEY` and `SETTINGS_KEY`: 32 random bytes each, from `openssl rand -base64 32`

**Keep a copy of `SETTINGS_KEY` somewhere safe. If it changes or gets lost, nobody's saved settings can be read again.** Changing `CODE_KEY` only makes codes that are on their way stop working and starts the daily limit of each network again.

After that the `account` workflow tests every change under `account/`, and on `main` it updates the database, deploys the worker and sets the secrets. Without `CLOUDFLARE_API_TOKEN` or a database id it skips the deploy.
