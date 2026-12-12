import { test } from 'node:test';
import assert from 'node:assert/strict';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import { mkdtemp, mkdir, readFile, rm, symlink, writeFile } from 'node:fs/promises';

const read = (p) => readFile(new URL(`../site/${p}`, import.meta.url), 'utf8');

function createMockDocument() {
  class MockText {
    constructor(text) {
      this.nodeType = 3;
      this.textContent = String(text);
    }
  }
  class MockFragment {
    constructor() {
      this.nodeType = 11;
      this.childNodes = [];
    }
    append(...nodes) {
      for (const node of nodes) {
        if (node?.nodeType === 11) this.childNodes.push(...node.childNodes);
        else this.childNodes.push(typeof node === 'string' ? new MockText(node) : node);
      }
    }
  }
  class MockElement extends MockFragment {
    constructor(tagName) {
      super();
      this.nodeType = 1;
      this.tagName = tagName.toUpperCase();
      this.attributes = new Map();
    }
    set className(value) {
      this.attributes.set('class', String(value));
    }
    get className() {
      return this.attributes.get('class') || '';
    }
    set textContent(value) {
      this.childNodes = [new MockText(value)];
    }
    get textContent() {
      return this.childNodes.map((child) => child.textContent).join('');
    }
    setAttribute(name, value) {
      this.attributes.set(name, String(value));
    }
    getAttribute(name) {
      return this.attributes.get(name) ?? null;
    }
    findAll(tagName) {
      const target = tagName.toUpperCase();
      const matches = [];
      const walk = (node) => {
        if (node.nodeType === 1 && node.tagName === target) matches.push(node);
        for (const child of node.childNodes || []) walk(child);
      };
      walk(this);
      return matches;
    }
  }
  return {
    createElement: (tag) => new MockElement(tag),
    createTextNode: (text) => new MockText(text),
    createDocumentFragment: () => new MockFragment(),
  };
}

function rawHttpRequest(port, method, rawPath) {
  return new Promise((resolve, reject) => {
    const req = http.request({ host: '127.0.0.1', port, method, path: rawPath }, (res) => {
      const chunks = [];
      res.on('data', (chunk) => chunks.push(chunk));
      res.on('end', () =>
        resolve({
          status: res.statusCode,
          headers: res.headers,
          body: Buffer.concat(chunks).toString('utf8'),
        }),
      );
    });
    req.on('error', reject);
    req.end();
  });
}

test('about page names the developers, without photos', async () => {
  const about = await read('about/index.html');
  for (const name of ['ademerci', 'ALeandro08', 'Diekartoffel19', 'DjordjeMojsilovic', 'NoelMoser'])
    assert.ok(about.includes(`<h3>${name}</h3>`), name);
  assert.ok(!about.includes('maelTBZ'));
  assert.ok(!about.includes('assets/team/'));
});

test('no blue-to-purple gradients', async () => {
  for (const css of ['assets/home.css', 'assets/style.css'])
    assert.doesNotMatch(await read(css), /#bf5af2|#5b247a|120, 80, 255|106, 60, 176/);
});

test('Christmas runs from 1 December to 4 January', async () => {
  const { isChristmas } = await import('../site/assets/christmas.mjs');
  assert.equal(isChristmas(new Date(2026, 11, 1)), true);
  assert.equal(isChristmas(new Date(2026, 11, 27)), true);
  assert.equal(isChristmas(new Date(2027, 0, 4, 23, 59)), true);
  assert.equal(isChristmas(new Date(2027, 0, 5)), false);
  assert.equal(isChristmas(new Date(2026, 10, 30)), false);
});

test('security headers and CSP are hardened in _headers', async () => {
  const headers = await read('_headers');
  assert.match(headers, /^\s+Strict-Transport-Security:\s*max-age=31536000;\s*includeSubDomains$/m);
  assert.match(headers, /^\s+X-Content-Type-Options:\s*nosniff$/m);
  assert.match(headers, /^\s+Referrer-Policy:\s*strict-origin-when-cross-origin$/m);
  assert.match(headers, /^\s+X-Frame-Options:\s*DENY$/m);
  assert.match(
    headers,
    /^\s+Permissions-Policy:\s*camera=\(\),\s*microphone=\(\),\s*geolocation=\(\),\s*payment=\(\),\s*usb=\(\)$/m,
  );
  assert.match(headers, /^\s+Cross-Origin-Opener-Policy:\s*same-origin$/m);
  assert.match(headers, /^\s+Cross-Origin-Resource-Policy:\s*same-origin$/m);

  const cspLine = headers.match(/^\s+Content-Security-Policy:\s*(.+)$/m)?.[1];
  assert.ok(cspLine, 'CSP header present');
  for (const directive of [
    "default-src 'self'",
    "img-src 'self'",
    "style-src 'self'",
    "script-src 'self'",
    "object-src 'none'",
    "base-uri 'none'",
    "frame-ancestors 'none'",
    "form-action 'none'",
    'upgrade-insecure-requests',
    'https://api.github.com',
    'https://stats.holmnotch.ch',
    'https://displaycatalog.mp.microsoft.com',
  ]) {
    assert.ok(cspLine.includes(directive), `CSP contains ${directive}`);
  }
});

test('officialUrl accepts canonical Holm GitHub URLs and rejects queries, fragments, and traversal', async () => {
  const { officialUrl } = await import('../site/assets/releases.mjs');
  assert.equal(
    officialUrl('https://github.com/ademerci/Holm/releases/tag/v2.9.2'),
    'https://github.com/ademerci/Holm/releases/tag/v2.9.2',
  );
  assert.equal(
    officialUrl('https://github.com/ademerci/Holm/releases/download/v2.9.2/Holm.exe', true),
    'https://github.com/ademerci/Holm/releases/download/v2.9.2/Holm.exe',
  );
  assert.equal(
    officialUrl(
      'https://github.com/ademerci/Holm/releases/download/v2.9.2/Holm-2.9.2-linux-x64.tar.gz',
      true,
    ),
    'https://github.com/ademerci/Holm/releases/download/v2.9.2/Holm-2.9.2-linux-x64.tar.gz',
  );

  const rejectedTags = [
    'https://github.com/ademerci/Holm/releases/tag/v2.9.2?utm=evil',
    'https://github.com/ademerci/Holm/releases/tag/v2.9.2?',
    'https://github.com/ademerci/Holm/releases/tag/v2.9.2#inject',
    'https://github.com/ademerci/Holm/releases/tag/v2.9.2#',
    'https://github.com/ademerci/Holm/releases/tag/',
    'https://github.com/ademerci/Holm/releases/tag/v2.9.2/extra',
    'https://github.com/ademerci/Holm/releases/tag/..',
    'https://github.com/ademerci/Holm/releases/tag/../tag/v2.9.2',
    'https://github.com/ademerci/Holm/releases/tag/%2e%2e',
    'https://github.com/ademerci/Holm/releases/tag/v2%2f..',
    'https://github.com/ademerci/Holm/releases/tag/v2\\evil',
    'https://github.com/ademerci/Holm/releases/tag/v2"onclick="alert(1)',
    'http://github.com/ademerci/Holm/releases/tag/v2.9.2',
    'https://evil.example/ademerci/Holm/releases/tag/v2.9.2',
    'https://user:pass@github.com/ademerci/Holm/releases/tag/v2.9.2',
    'https://github.com:443/ademerci/Holm/releases/tag/v2.9.2',
    'https://github.com:8443/ademerci/Holm/releases/tag/v2.9.2',
    'javascript:alert(1)',
    ' https://github.com/ademerci/Holm/releases/tag/v2.9.2 ',
    null,
    '',
  ];
  for (const url of rejectedTags) {
    assert.equal(officialUrl(url), null, `tag URL must be rejected: ${String(url)}`);
  }

  const rejectedAssets = [
    'https://github.com/ademerci/Holm/releases/download/v2.9.2/Holm.exe?token=abc',
    'https://github.com/ademerci/Holm/releases/download/v2.9.2/Holm.exe#frag',
    'https://github.com/ademerci/Holm/releases/download/v2.9.2/',
    'https://github.com/ademerci/Holm/releases/download/v2.9.2',
    'https://github.com/ademerci/Holm/releases/download/v2.9.2/sub/Holm.exe',
    'https://github.com/ademerci/Holm/releases/download/v2.9.2/%2e%2e',
    'https://github.com/ademerci/Holm/releases/tag/v2.9.2',
  ];
  for (const url of rejectedAssets) {
    assert.equal(officialUrl(url, true), null, `asset URL must be rejected: ${String(url)}`);
  }
});

test('fetchReleases caps pagination at MAX_PAGES and always omits credentials', async () => {
  const { fetchReleases, MAX_PAGES } = await import('../site/assets/releases.mjs');
  assert.equal(MAX_PAGES, 10);

  let calls = 0;
  const seenCredentials = [];
  const makeBatch = (page) =>
    Array.from({ length: 100 }, (_, i) => {
      const tag = `v1.${page}.${i}`;
      return {
        tag_name: tag,
        name: `Holm ${tag}`,
        published_at: `2026-12-${String((page % 28) + 1).padStart(2, '0')}T00:00:00Z`,
        html_url: `https://github.com/ademerci/Holm/releases/tag/${tag}`,
        prerelease: false,
        body: 'Release notes',
        assets: [],
      };
    });

  const releases = await fetchReleases(
    async (url, opts) => {
      calls++;
      assert.ok(url.endsWith(`&page=${calls}`), url);
      seenCredentials.push(opts?.credentials);
      return { ok: true, json: async () => makeBatch(calls) };
    },
    { credentials: 'include' },
  );

  assert.equal(calls, MAX_PAGES);
  assert.equal(releases.length, MAX_PAGES * 100);
  assert.ok(seenCredentials.every((c) => c === 'omit'));

  const snapshot = JSON.parse(await read('assets/releases.json'));
  const snapshotList = Array.isArray(snapshot) ? snapshot : snapshot.releases;
  const { normalizeReleases } = await import('../site/assets/releases.mjs');
  assert.equal(normalizeReleases(snapshotList).length, snapshotList.length);
});

test('release rendering is XSS-safe and client.js avoids innerHTML sinks', async () => {
  const { releaseHtml, renderReleaseElement } = await import('../site/assets/releases.mjs');
  const payload = {
    tag_name: 'v2.9.2',
    name: 'Holm <script>alert(1)</script>',
    published_at: '2026-12-12T12:00:00Z',
    html_url: 'https://github.com/ademerci/Holm/releases/tag/v2.9.2?x="><script>',
    prerelease: false,
    body: [
      '### <img src=x onerror=alert(1)>',
      '- **Safe** `<code>` *italic* <script>evil()</script>',
      '![remote](https://evil.example/track.png)',
    ].join('\n'),
    assets: [
      {
        name: 'Holm.exe',
        size: 1000,
        download_count: 1,
        browser_download_url: 'javascript:alert(1)',
      },
      {
        name: 'Holm-2.9.2-linux-x64.tar.gz',
        size: 2000,
        download_count: 1,
        browser_download_url:
          'https://github.com/ademerci/Holm/releases/download/v2.9.2/Holm-2.9.2-linux-x64.tar.gz',
      },
    ],
  };

  const html = releaseHtml(payload, 0);
  assert.ok(!html.includes('<script>'));
  assert.ok(!html.includes('<img '));
  assert.ok(!html.includes('javascript:alert(1)'));
  assert.ok(!html.includes('?x='));
  assert.ok(
    html.includes(
      'href="https://github.com/ademerci/Holm/releases/download/v2.9.2/Holm-2.9.2-linux-x64.tar.gz"',
    ),
  );

  const doc = createMockDocument();
  const article = renderReleaseElement(payload, 0, doc);
  assert.equal(article.tagName, 'ARTICLE');
  assert.equal(article.getAttribute('data-prerelease'), 'false');
  assert.equal(article.findAll('script').length, 0);
  assert.equal(article.findAll('img').length, 0);
  assert.equal(article.findAll('h2')[0].textContent, 'Holm <script>alert(1)</script>');
  assert.equal(article.findAll('details')[0].getAttribute('open'), '');
  assert.equal(article.findAll('strong')[0].textContent, 'Safe');
  assert.equal(article.findAll('code')[0].textContent, '<code>');
  assert.equal(article.findAll('em')[0].textContent, 'italic');
  const anchors = article.findAll('a');
  assert.equal(anchors.length, 1);
  assert.equal(
    anchors[0].getAttribute('href'),
    'https://github.com/ademerci/Holm/releases/download/v2.9.2/Holm-2.9.2-linux-x64.tar.gz',
  );

  const clientSource = await read('assets/client.js');
  assert.doesNotMatch(
    clientSource,
    /\.(?:innerHTML|outerHTML)\b|insertAdjacentHTML|document\.write/,
  );
});

test('serve.mjs blocks traversal, symlinks, protocol-relative redirects, and unsafe methods', async () => {
  const { resolveSafePath, createStaticServer } = await import('../scripts/serve.mjs');
  const tmpDir = await mkdtemp(path.join(os.tmpdir(), 'holm-site-test-'));
  const outsideDir = await mkdtemp(path.join(os.tmpdir(), 'holm-site-outside-'));
  try {
    await writeFile(path.join(tmpDir, 'index.html'), '<h1>Home</h1>');
    await writeFile(path.join(tmpDir, '404.html'), '<h1>404</h1>');
    await mkdir(path.join(tmpDir, 'docs'));
    await writeFile(path.join(tmpDir, 'docs', 'index.html'), '<h1>Docs</h1>');
    await writeFile(path.join(outsideDir, 'index.html'), '<h1>Secret</h1>');
    await symlink(
      outsideDir,
      path.join(tmpDir, 'escape'),
      process.platform === 'win32' ? 'junction' : 'dir',
    );

    assert.equal(resolveSafePath(tmpDir, '/', '/../secret').status, 403);
    assert.equal(resolveSafePath(tmpDir, '/', '/%2e%2e/secret').status, 403);
    assert.equal(resolveSafePath(tmpDir, '/', '/%5c..%5csecret').status, 400);
    assert.equal(resolveSafePath(tmpDir, '/', '/index.html%00.png').status, 400);
    assert.equal(resolveSafePath(tmpDir, '/', '//evil.example/').status, 400);
    assert.equal(resolveSafePath(tmpDir, '/', '/%2f/evil.example').status, 400);
    assert.equal(resolveSafePath(tmpDir, '/', '/docs/index.html?v=1').status, 200);

    const server = createStaticServer(tmpDir, '/');
    await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
    const { port } = server.address();
    try {
      const ok = await rawHttpRequest(port, 'GET', '/');
      assert.equal(ok.status, 200);
      assert.equal(ok.body, '<h1>Home</h1>');
      assert.equal(ok.headers['x-content-type-options'], 'nosniff');
      assert.equal(ok.headers['x-frame-options'], 'DENY');
      assert.equal(ok.headers['referrer-policy'], 'strict-origin-when-cross-origin');

      const post = await rawHttpRequest(port, 'POST', '/');
      assert.equal(post.status, 405);
      assert.equal(post.headers.allow, 'GET, HEAD');

      const redirect = await rawHttpRequest(port, 'GET', '/docs');
      assert.equal(redirect.status, 301);
      assert.equal(redirect.headers.location, '/docs/');

      const traversal = await rawHttpRequest(port, 'GET', '/%2e%2e/package.json');
      assert.equal(traversal.status, 403);

      const escapeLink = await rawHttpRequest(port, 'GET', '/escape/index.html');
      assert.equal(escapeLink.status, 403);

      const doubleSlash = await rawHttpRequest(port, 'GET', '//evil.example');
      assert.equal(doubleSlash.status, 400);
    } finally {
      await new Promise((resolve) => server.close(resolve));
    }
  } finally {
    await rm(tmpDir, { recursive: true, force: true });
    await rm(outsideDir, { recursive: true, force: true });
  }
});

test('firebase/firestore.rules enforces per-section caps, exact schema, and deny-all fallback', async () => {
  const rules = await readFile(new URL('../../firebase/firestore.rules', import.meta.url), 'utf8');
  assert.match(rules, /^rules_version = '2';/m);
  assert.match(rules, /match \/users\/\{uid\}/);
  assert.match(rules, /match \/sync\/\{section\}/);
  assert.match(rules, /section == 'identity'\s*\?\s*4096/);
  assert.match(rules, /section == 'achievements'\s*\?\s*65536/);
  assert.match(rules, /section == 'settings'\s*\?\s*131072/);
  assert.match(rules, /section == 'profile'\s*\?\s*131072/);
  assert.match(rules, /section == 'friends'\s*\?\s*524288/);
  assert.match(rules, /request\.resource\.data\.keys\(\)\.hasOnly\(\[field\]\)/);
  assert.match(rules, /request\.resource\.data\.keys\(\)\.hasAll\(\[field\]\)/);
  assert.match(rules, /request\.resource\.data\[field\] is string/);
  assert.match(rules, /sealed\('vault',\s*83,\s*200\)/);
  assert.match(rules, /!\('vault' in resource\.data\)/);
  assert.match(rules, /sealed\('data',\s*42,\s*sectionLimit\(section\)\)/);
  assert.match(rules, /allow get, delete: if owner\(uid\);/);
  assert.match(rules, /allow get, delete: if owner\(uid\) && isSection\(section\);/);
  assert.doesNotMatch(rules, /allow read, delete:/);
  assert.match(rules, /match \/\{document=\*\*\}\s*\{\s*allow read, write: if false;\s*\}/);
});
