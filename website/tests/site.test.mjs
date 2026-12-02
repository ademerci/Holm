import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { loadStoreVersion } from '../site/assets/store-release.mjs';

const read = (p) => readFile(new URL(`../site/${p}`, import.meta.url), 'utf8');

test('about page names the developers, without photos', async () => {
  const about = await read('about/index.html');
  for (const name of ['ademerci', 'ALeandro08', 'Diekartoffel19', 'DjordjeMojsilovic', 'NoelMoser'])
    assert.ok(about.includes(`<h3>${name}</h3>`), name);
  assert.ok(!about.includes('maelTBZ'));
  assert.ok(!about.includes('assets/team/'));
  assert.match(about, /<h3>ALeandro08<\/h3><p>Co-founded Holm and is its second lead developer/);
});

test('no blue-to-purple gradients', async () => {
  for (const css of ['assets/home.css', 'assets/style.css'])
    assert.doesNotMatch(await read(css), /#bf5af2|#5b247a|120, 80, 255|106, 60, 176/);
});

test('Store version comes from the newest public Holm x64 package', async () => {
  const sku = (SkuType, names) => ({
    Sku: {
      SkuType,
      Properties: { Packages: names.map((PackageFullName) => ({ PackageFullName })) },
    },
  });
  const payload = {
    Product: {
      ProductId: '9NZF994ZPFMH',
      DisplaySkuAvailabilities: [
        sku('trial', ['HolmTeam.HolmforWindows_3.0.0.0_x64__2jmhnt2pkv2gj']),
        sku('full', [
          'HolmTeam.HolmforWindows_2.10.0.0_x64__2jmhnt2pkv2gj',
          'HolmTeam.HolmforWindows_2.9.0.0_x64__2jmhnt2pkv2gj',
          'HolmTeam.HolmforWindows_3.0.0.0_arm64__2jmhnt2pkv2gj',
          'OtherApp_3.0.0.0_x64__2jmhnt2pkv2gj',
        ]),
      ],
    },
  };
  assert.equal(await loadStoreVersion(async () => Response.json(payload)), 'v2.10.0');
});

test('Store lookup failures leave the listing links as fallbacks', async () => {
  assert.equal(await loadStoreVersion(async () => new Response(null, { status: 503 })), null);
  assert.equal(await loadStoreVersion(async () => Response.json({ Product: {} })), null);
  for (const [page, labels] of [
    ['download', 2],
    ['changelog', 1],
    ['docs/installation', 1],
    ['docs/updates', 1],
  ]) {
    const html = await read(`${page}/index.html`);
    assert.equal([...html.matchAll(/\bdata-store-version\b/g)].length, labels, page);
    assert.match(html, /apps\.microsoft\.com\/detail\/9NZF994ZPFMH" data-store-version/, page);
  }
});
