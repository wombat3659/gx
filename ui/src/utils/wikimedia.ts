import type { WikiPhotoMeta } from '../types';
import { isAllowedFreeLicense } from './vaultEngine';

const CACHE_KEY = 'gx_wiki_photo_cache_v3';
const CACHE_TTL_MS = 1000 * 60 * 60 * 24 * 7; // 7 days

interface WikiPageResponse {
  query?: {
    pages?: Record<
      string,
      {
        title?: string;
        imageinfo?: Array<{
          thumburl?: string;
          url?: string;
          mime?: string;
          width?: number;
          height?: number;
          descriptionurl?: string;
          extmetadata?: {
            LicenseShortName?: { value?: string };
            Artist?: { value?: string };
            ObjectName?: { value?: string };
          };
        }>;
      }
    >;
  };
}

function stripHtml(raw: string): string {
  return raw.replace(/<[^>]+>/g, '').replace(/\s+/g, ' ').trim();
}

function delay(ms: number): Promise<void> {
  return new Promise((resolve) => window.setTimeout(resolve, ms));
}

export function loadPhotoCache(): Record<string, WikiPhotoMeta> {
  try {
    const raw = localStorage.getItem(CACHE_KEY);
    if (!raw) return {};
    const parsed = JSON.parse(raw) as Record<string, WikiPhotoMeta>;
    const now = Date.now();
    const valid: Record<string, WikiPhotoMeta> = {};
    for (const [k, v] of Object.entries(parsed)) {
      if (v && v.url && now - (v.fetchedAt || 0) < CACHE_TTL_MS) {
        valid[k] = v;
      }
    }
    return valid;
  } catch {
    return {};
  }
}

export function savePhotoCache(cache: Record<string, WikiPhotoMeta>): void {
  try {
    localStorage.setItem(CACHE_KEY, JSON.stringify(cache));
  } catch {
    // Ignore quota errors
  }
}

export async function fetchWikimediaPhoto(query: string, attempt = 0): Promise<WikiPhotoMeta | null> {
  const search = `${query} filetype:bitmap`;
  const endpoint =
    'https://commons.wikimedia.org/w/api.php' +
    `?action=query&generator=search&gsrnamespace=6&gsrlimit=12&gsrsearch=${encodeURIComponent(search)}` +
    '&prop=imageinfo&iiprop=url|extmetadata|mime|size&iiurlwidth=800&format=json&origin=*';

  try {
    const controller = new AbortController();
    const timer = window.setTimeout(() => controller.abort(), 6000);
    const res = await fetch(endpoint, { signal: controller.signal });
    window.clearTimeout(timer);

    if (res.status === 429 && attempt < 1) {
      await delay(1400);
      return fetchWikimediaPhoto(query, attempt + 1);
    }
    if (!res.ok) return null;

    const data = (await res.json()) as WikiPageResponse;
    const pages = data.query?.pages ? Object.values(data.query.pages) : [];

    // Prefer landscape JPEG photography with verified PD / CC0 / CC-BY / CC-BY-SA licenses
    const candidates = pages
      .map((page) => {
        const info = page.imageinfo?.[0];
        if (!info) return null;
        const mime = (info.mime || '').toLowerCase();
        if (mime !== 'image/jpeg' && mime !== 'image/png' && mime !== 'image/webp') return null;
        const url = info.thumburl || info.url;
        if (!url) return null;
        const license = stripHtml(info.extmetadata?.LicenseShortName?.value || '');
        if (!isAllowedFreeLicense(license)) return null;
        const w = info.width || 0;
        const h = info.height || 0;
        const isLandscape = w >= h && w >= 500;
        const isJpeg = mime === 'image/jpeg';
        const score = (isLandscape ? 4 : 0) + (isJpeg ? 2 : 0) + (w >= 800 ? 1 : 0);
        return { page, info, url, license, score };
      })
      .filter((x): x is NonNullable<typeof x> => x !== null)
      .sort((a, b) => b.score - a.score);

    const best = candidates[0];
    if (!best) return null;

    const author = stripHtml(best.info.extmetadata?.Artist?.value || 'Wikimedia Commons Contributor').slice(0, 80);
    const rawTitle = (best.page.title || '').replace(/^File:/i, '').replace(/\.[^.]+$/, '');
    const title = stripHtml(best.info.extmetadata?.ObjectName?.value || rawTitle).slice(0, 90);

    return {
      url: best.url,
      title: title || query,
      author: author || 'Wikimedia Commons Contributor',
      license: best.license || 'Public Domain / CC',
      descriptionUrl: best.info.descriptionurl || 'https://commons.wikimedia.org',
      fetchedAt: Date.now(),
    };
  } catch {
    return null;
  }
}

export async function fetchWikimediaPhotoBatch(
  items: Array<{ id: string; query: string }>,
  onResolved: (id: string, meta: WikiPhotoMeta) => void,
  isCancelled: () => boolean
): Promise<void> {
  for (let i = 0; i < items.length; i++) {
    if (isCancelled()) return;
    const item = items[i];
    const meta = await fetchWikimediaPhoto(item.query);
    if (isCancelled()) return;
    if (meta) {
      onResolved(item.id, meta);
    }
    if (i < items.length - 1) {
      await delay(550);
    }
  }
}
