const productId = '9NZF994ZPFMH';
const catalog = `https://displaycatalog.mp.microsoft.com/v7.0/products/${productId}?market=US&languages=en-US`;
const packageName = /^HolmTeam\.HolmforWindows_((?:\d{1,5}\.){3}\d{1,5})_x64__2jmhnt2pkv2gj$/i;
const versionOrder = new Intl.Collator('en', { numeric: true });

export async function loadStoreVersion(fetcher = fetch) {
  try {
    const response = await fetcher(catalog, {
      credentials: 'omit',
      referrerPolicy: 'no-referrer',
      signal: AbortSignal.timeout(8000),
    });
    if (!response.ok) return null;

    const { Product: product } = await response.json();
    if (product?.ProductId !== productId) return null;
    const publicSku = product.DisplaySkuAvailabilities.find(({ Sku }) => Sku?.SkuType === 'full');
    const versions = publicSku?.Sku.Properties?.Packages.map(
      (pkg) => packageName.exec(pkg.PackageFullName)?.[1],
    ).filter(Boolean);
    const latest = versions?.sort(versionOrder.compare).at(-1);
    return latest ? `v${latest.replace(/\.0$/, '')}` : null;
  } catch {
    return null;
  }
}
