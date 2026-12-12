import http from 'node:http';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { readFile, realpath, stat } from 'node:fs/promises';

const types = {
  '.html': 'text/html; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.mjs': 'text/javascript; charset=utf-8',
  '.json': 'application/json',
  '.png': 'image/png',
  '.svg': 'image/svg+xml',
  '.xml': 'application/xml',
  '.txt': 'text/plain',
};

function isWithinRoot(rootDir, candidate) {
  const rel = path.relative(rootDir, candidate);
  return rel === '' || (!rel.startsWith('..') && !path.isAbsolute(rel));
}

export function resolveSafePath(rootDir, basePath, rawUrl) {
  if (typeof rawUrl !== 'string' || !rawUrl || /[\u0000-\u001f\u007f\\]/.test(rawUrl)) {
    return { status: 400 };
  }
  const normalizedBase = basePath.endsWith('/') ? basePath : `${basePath}/`;
  const rawPathname = rawUrl.split(/[?#]/, 1)[0];
  if (!rawPathname.startsWith('/') || rawPathname.startsWith('//')) {
    return { status: 400 };
  }
  let decoded;
  try {
    decoded = decodeURIComponent(rawPathname);
  } catch {
    return { status: 400 };
  }
  if (/[\u0000-\u001f\u007f\\]/.test(decoded) || decoded.startsWith('//')) {
    return { status: 400 };
  }
  const segments = decoded.split('/');
  if (segments.some((segment) => segment === '..' || segment === '.')) {
    return { status: 403 };
  }
  if (decoded === '/' && normalizedBase !== '/') {
    return { status: 302, location: normalizedBase };
  }
  if (!decoded.startsWith(normalizedBase)) {
    return { status: 404 };
  }
  const relative = decoded.slice(normalizedBase.length).replace(/^\/+/, '');
  const resolvedRoot = path.resolve(rootDir);
  const target = path.resolve(resolvedRoot, relative);
  if (!isWithinRoot(resolvedRoot, target)) {
    return { status: 403 };
  }
  return { status: 200, requestPath: decoded, target };
}

export function createStaticServer(rootDir, basePath = '/') {
  const resolvedRoot = path.resolve(rootDir);
  return http.createServer(async (req, res) => {
    try {
      res.setHeader('X-Content-Type-Options', 'nosniff');
      res.setHeader('X-Frame-Options', 'DENY');
      res.setHeader('Referrer-Policy', 'strict-origin-when-cross-origin');
      res.setHeader('Cache-Control', 'no-store');

      if (req.method !== 'GET' && req.method !== 'HEAD') {
        res.writeHead(405, { Allow: 'GET, HEAD' });
        return res.end('Method not allowed');
      }

      const resolved = resolveSafePath(resolvedRoot, basePath, req.url || '/');
      if (resolved.status === 302) {
        res.writeHead(302, { Location: resolved.location });
        return res.end();
      }
      if (resolved.status !== 200) {
        res.writeHead(resolved.status);
        return res.end(resolved.status === 404 ? 'Not found' : '');
      }

      const realRoot = await realpath(resolvedRoot);
      let target = resolved.target;
      let statusCode = 200;
      try {
        const realTarget = await realpath(target);
        if (!isWithinRoot(realRoot, realTarget)) {
          res.writeHead(403);
          return res.end();
        }
        if ((await stat(realTarget)).isDirectory()) {
          if (!resolved.requestPath.endsWith('/')) {
            const safeLocation = `/${resolved.requestPath.replace(/^\/+/, '').replace(/\/+/g, '/')}/`;
            res.writeHead(301, { Location: safeLocation });
            return res.end();
          }
          const indexPath = path.join(realTarget, 'index.html');
          const realIndex = await realpath(indexPath);
          if (!isWithinRoot(realRoot, realIndex)) {
            res.writeHead(403);
            return res.end();
          }
          target = realIndex;
        } else {
          target = realTarget;
        }
      } catch {
        target = path.join(realRoot, '404.html');
        statusCode = 404;
      }

      const bytes = await readFile(target);
      res.statusCode = statusCode;
      res.setHeader('Content-Type', types[path.extname(target)] || 'application/octet-stream');
      if (req.method === 'HEAD') return res.end();
      res.end(bytes);
    } catch {
      res.writeHead(400);
      res.end('Bad request');
    }
  });
}

const isMain = process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (isMain) {
  const root = path.resolve(fileURLToPath(new URL('../dist/', import.meta.url)));
  const { base } = JSON.parse(await readFile(path.join(root, 'build.json'), 'utf8'));
  const port = Number(process.env.PORT || 4321);
  const server = createStaticServer(root, base);
  server.listen(port, '127.0.0.1', () => console.log(`Local: http://127.0.0.1:${port}${base}`));
}
