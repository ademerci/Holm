# Holm website

The site at [holmnotch.ch](https://holmnotch.ch), kept as finished static files in `site/`. Edit those files directly.

```powershell
npm ci
npm run build   # copies site/ to dist/
npm test        # developers on About, no blue-to-purple gradients
npm run preview # http://127.0.0.1:4321
```

holmnotch.ch is served by the Cloudflare Worker `holm-website` (static assets only, [`wrangler.jsonc`](wrangler.jsonc)). The *Website* workflow publishes it: every push to `main` that touches `website/`, and every run by hand with *deploy* on (a release starts one), uploads the tested build with the repository secret `CLOUDFLARE_API_TOKEN` and makes it the live version (job *worker*). GitHub Pages gets the same build but does not serve the domain.

By hand, after `npm run build`, from a terminal signed in with `npx wrangler login`:

```powershell
npx wrangler versions upload -c wrangler.jsonc
npx wrangler versions deploy --version-id <id> --percentage 100 -c wrangler.jsonc
```

Release lists on the download and changelog pages load live from GitHub in the browser.
