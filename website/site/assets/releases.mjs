export const REPO = 'https://github.com/ademerci/Holm';
export const API = 'https://api.github.com/repos/ademerci/Holm/releases?per_page=100';
export const TTL = 15 * 60 * 1000;
export const MAX_PAGES = 10;
export const escapeHtml = (value = '') =>
  String(value).replace(
    /[&<>"']/g,
    (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c],
  );
export function officialUrl(value, asset = false) {
  if (typeof value !== 'string' || !value || value.length > 512) return null;
  if (value !== value.trim() || /[\u0000-\u0020\u007f"'<>\\?#]/.test(value)) return null;
  try {
    const prefix = `/ademerci/Holm/releases/${asset ? 'download/' : 'tag/'}`;
    const fullPrefix = `https://github.com${prefix}`;
    if (!value.startsWith(fullPrefix)) return null;
    const rawSegments = value.slice(fullPrefix.length).split('/');
    if (
      rawSegments.length !== (asset ? 2 : 1) ||
      rawSegments.some((segment) => !segment || segment === '.' || segment === '..')
    ) {
      return null;
    }
    const u = new URL(value);
    if (
      u.protocol !== 'https:' ||
      u.hostname !== 'github.com' ||
      u.username ||
      u.password ||
      u.port ||
      u.search ||
      u.hash ||
      !u.pathname.startsWith(prefix)
    ) {
      return null;
    }
    const segments = u.pathname.slice(prefix.length).split('/');
    if (segments.length !== (asset ? 2 : 1)) return null;
    for (const segment of segments) {
      if (!segment) return null;
      const decoded = decodeURIComponent(segment);
      if (
        !decoded ||
        decoded === '.' ||
        decoded === '..' ||
        /[\\/\u0000-\u001f\u007f]/.test(decoded)
      ) {
        return null;
      }
    }
    return u.href;
  } catch {
    return null;
  }
}
export function normalizeReleases(data) {
  if (!Array.isArray(data)) throw new Error('Expected a release list');
  return data
    .filter(
      (r) =>
        r &&
        !r.draft &&
        typeof r.tag_name === 'string' &&
        officialUrl(r.html_url) &&
        Number.isFinite(Date.parse(r.published_at)),
    )
    .map((r) => ({
      tag_name: r.tag_name,
      name: String(r.name || r.tag_name),
      published_at: r.published_at,
      html_url: officialUrl(r.html_url),
      prerelease: r.prerelease === true,
      body: typeof r.body === 'string' ? r.body : '',
      assets: (Array.isArray(r.assets) ? r.assets : [])
        .filter(
          (a) =>
            a &&
            typeof a.name === 'string' &&
            Number.isFinite(a.size) &&
            a.size >= 0 &&
            officialUrl(a.browser_download_url, true),
        )
        .map((a) => ({
          name: a.name,
          size: a.size,
          download_count:
            Number.isSafeInteger(a.download_count) && a.download_count >= 0 ? a.download_count : 0,
          browser_download_url: officialUrl(a.browser_download_url, true),
        })),
    }))
    .sort((a, b) => Date.parse(b.published_at) - Date.parse(a.published_at));
}
export const downloadTotal = (releases) =>
  releases.reduce(
    (sum, release) =>
      sum +
      release.assets
        .filter((asset) => asset.name === 'Holm.exe' || /^Holm-.*-win-x64\.zip$/.test(asset.name))
        .reduce((total, asset) => total + asset.download_count, 0),
    0,
  );
export function combinedDownloads(github, store) {
  if (!Number.isSafeInteger(github) || github < 0) return null;
  if (store === null) return { count: github, complete: false };
  if (!Number.isSafeInteger(store) || store < 0 || !Number.isSafeInteger(github + store))
    return null;
  return { count: github + store, complete: true };
}
export async function fetchReleases(fetcher, options) {
  const all = [];
  const requestOptions = { ...options, credentials: 'omit' };
  for (let page = 1; page <= MAX_PAGES; page++) {
    const response = await fetcher(`${API}&page=${page}`, requestOptions);
    if (!response.ok) throw new Error(`HTTP ${response.status}`);
    const batch = await response.json();
    if (!Array.isArray(batch)) throw new Error('Expected a release list');
    all.push(...batch);
    if (batch.length < 100) return normalizeReleases(all);
  }
  return normalizeReleases(all);
}
export const latestRelease = (releases) =>
  releases.find((r) => !r.prerelease && r.assets.some((a) => a.name === 'Holm.exe'));
export const releaseAsset = (r) => r?.assets.find((a) => a.name === 'Holm.exe');
/** The archives shown next to Holm.exe, by what they're for; other files get no link. */
export const assetLabel = (name) =>
  /^Holm-.*-win-x64\.zip$/.test(name)
    ? 'Windows x64 ZIP'
    : /^Holm-.*-linux-x64\.tar\.gz$/.test(name)
      ? 'Linux x64'
      : null;
export const dateLabel = (value) =>
  new Intl.DateTimeFormat('en-GB', {
    day: 'numeric',
    month: 'long',
    year: 'numeric',
    timeZone: 'UTC',
  }).format(new Date(value));
export const sizeLabel = (bytes) => `${(bytes / 1_000_000).toFixed(1)} MB`;
export async function loadReleaseFeed({
  fetcher = fetch,
  readCache = () => null,
  writeCache = () => {},
  now = Date.now(),
  snapshotAt = 0,
} = {}) {
  let cached, saved;
  try {
    cached = readCache();
    if (
      cached &&
      Number.isFinite(cached.fetched) &&
      cached.fetched <= now &&
      cached.fetched >= snapshotAt
    ) {
      const normalized = normalizeReleases(cached.releases);
      if (normalized.length) saved = normalized;
    }
  } catch {}
  if (saved && now - cached.fetched < TTL)
    return { releases: saved, source: 'cache', checkedAt: cached.fetched };
  try {
    const releases = await fetchReleases(fetcher, {
      credentials: 'omit',
      headers: { Accept: 'application/vnd.github+json' },
      signal: AbortSignal.timeout(8000),
    });
    if (!releases.length) throw new Error('No usable release data');
    try {
      writeCache({ fetched: now, releases });
    } catch {}
    return { releases, source: 'live', checkedAt: now };
  } catch {
    return saved
      ? { releases: saved, source: 'stale', checkedAt: cached.fetched }
      : { releases: null, source: 'snapshot' };
  }
}
// Deliberately small, escaped Markdown renderer. Raw HTML and remote images never run.
export function notesHtml(text) {
  const inline = (s) =>
    escapeHtml(s)
      .replace(/`([^`]+)`/g, '<code>$1</code>')
      .replace(/\*\*([^*]+)\*\*/g, '<strong>$1</strong>')
      .replace(/(?<!\*)\*([^*]+)\*(?!\*)/g, '<em>$1</em>');
  let html = '',
    list = false,
    paragraph = [];
  const flush = () => {
    if (paragraph.length) {
      html += `<p>${inline(paragraph.join(' '))}</p>`;
      paragraph = [];
    }
  };
  for (const line of String(text ?? '').split(/\r?\n/)) {
    if (/^!\[/.test(line) || /^\|/.test(line)) continue;
    if (/^- /.test(line)) {
      flush();
      if (!list) {
        html += '<ul>';
        list = true;
      }
      html += `<li>${inline(line.slice(2))}</li>`;
      continue;
    }
    if (list) {
      html += '</ul>';
      list = false;
    }
    if (/^#{1,6} /.test(line)) {
      flush();
      html += `<h3>${inline(line.replace(/^#+ /, ''))}</h3>`;
    } else if (!line.trim()) flush();
    else paragraph.push(line);
  }
  flush();
  return html + (list ? '</ul>' : '');
}
export function releaseHtml(r, index) {
  const notesUrl = officialUrl(r.html_url);
  const links = [
    notesUrl ? `<a href="${escapeHtml(notesUrl)}">Full release notes ↗</a>` : '',
    ...(Array.isArray(r.assets) ? r.assets : [])
      .filter((a) => a && (a.name === 'Holm.exe' || assetLabel(a.name)))
      .map((a) => {
        const assetUrl = officialUrl(a.browser_download_url, true);
        return assetUrl
          ? `<a href="${escapeHtml(assetUrl)}">${escapeHtml(a.name)} ↓</a>`
          : '';
      }),
  ].join('');
  return `<article class="release" data-prerelease="${r.prerelease === true}"><div class="release-meta"><time datetime="${escapeHtml(r.published_at)}">${escapeHtml(dateLabel(r.published_at))}</time><span class="tag ${r.prerelease ? 'preview' : ''}">${r.prerelease ? 'Prerelease' : 'Public release'}</span></div><div><h2>${escapeHtml(r.name)}</h2><p class="release-channel">GitHub release</p><details ${index === 0 ? 'open' : ''}><summary>What’s changed</summary><div class="release-notes">${notesHtml(r.body || 'Read the release notes on GitHub.')}</div></details><div class="release-links">${links}</div></div></article>`;
}
const INLINE_TOKEN = /`([^`]+)`|\*\*([^*]+)\*\*|(?<!\*)\*([^*]+)\*(?!\*)/g;
function appendInlineNodes(parent, text, doc) {
  let last = 0;
  for (const match of text.matchAll(INLINE_TOKEN)) {
    if (match.index > last) parent.append(doc.createTextNode(text.slice(last, match.index)));
    const tag =
      match[1] !== undefined ? 'code' : match[2] !== undefined ? 'strong' : 'em';
    const el = doc.createElement(tag);
    el.textContent = match[1] ?? match[2] ?? match[3];
    parent.append(el);
    last = match.index + match[0].length;
  }
  if (last < text.length) parent.append(doc.createTextNode(text.slice(last)));
}
export function renderNotesFragment(text, doc = document) {
  const fragment = doc.createDocumentFragment();
  let list = null;
  let paragraph = [];
  const flush = () => {
    if (!paragraph.length) return;
    const p = doc.createElement('p');
    appendInlineNodes(p, paragraph.join(' '), doc);
    fragment.append(p);
    paragraph = [];
  };
  for (const line of String(text ?? '').split(/\r?\n/)) {
    if (/^!\[/.test(line) || /^\|/.test(line)) continue;
    if (/^- /.test(line)) {
      flush();
      if (!list) {
        list = doc.createElement('ul');
        fragment.append(list);
      }
      const li = doc.createElement('li');
      appendInlineNodes(li, line.slice(2), doc);
      list.append(li);
      continue;
    }
    list = null;
    if (/^#{1,6} /.test(line)) {
      flush();
      const h3 = doc.createElement('h3');
      appendInlineNodes(h3, line.replace(/^#+ /, ''), doc);
      fragment.append(h3);
    } else if (!line.trim()) flush();
    else paragraph.push(line);
  }
  flush();
  return fragment;
}
export function renderReleaseElement(r, index, doc = document) {
  const article = doc.createElement('article');
  article.className = 'release';
  article.setAttribute('data-prerelease', String(r.prerelease === true));

  const meta = doc.createElement('div');
  meta.className = 'release-meta';
  const time = doc.createElement('time');
  time.setAttribute('datetime', String(r.published_at ?? ''));
  time.textContent = dateLabel(r.published_at);
  const tag = doc.createElement('span');
  tag.className = r.prerelease ? 'tag preview' : 'tag';
  tag.textContent = r.prerelease ? 'Prerelease' : 'Public release';
  meta.append(time, tag);

  const content = doc.createElement('div');
  const title = doc.createElement('h2');
  title.textContent = String(r.name ?? '');
  const channel = doc.createElement('p');
  channel.className = 'release-channel';
  channel.textContent = 'GitHub release';

  const details = doc.createElement('details');
  if (index === 0) details.setAttribute('open', '');
  const summary = doc.createElement('summary');
  summary.textContent = 'What’s changed';
  const notes = doc.createElement('div');
  notes.className = 'release-notes';
  notes.append(renderNotesFragment(r.body || 'Read the release notes on GitHub.', doc));
  details.append(summary, notes);

  const links = doc.createElement('div');
  links.className = 'release-links';
  const notesUrl = officialUrl(r.html_url);
  if (notesUrl) {
    const notesLink = doc.createElement('a');
    notesLink.setAttribute('href', notesUrl);
    notesLink.textContent = 'Full release notes ↗';
    links.append(notesLink);
  }
  for (const a of Array.isArray(r.assets) ? r.assets : []) {
    if (!a || !(a.name === 'Holm.exe' || assetLabel(a.name))) continue;
    const assetUrl = officialUrl(a.browser_download_url, true);
    if (!assetUrl) continue;
    const assetLink = doc.createElement('a');
    assetLink.setAttribute('href', assetUrl);
    assetLink.textContent = `${a.name} ↓`;
    links.append(assetLink);
  }

  content.append(title, channel, details, links);
  article.append(meta, content);
  return article;
}
