// SPDX-License-Identifier: GPL-3.0-only
import init, {convert_map, detect_packages, register_store_package} from './pkg/__BUILD_VERSION__/x2railx.js';

const STORE_ORIGIN = 'https://railab.cc';
const loadedPackages = new Set();

async function ensurePackage(city) {
  if (loadedPackages.has(city)) return;
  const sameOrigin = new URL(`/store/packages/${city}.rails`, self.location.href).href;
  const remote = `${STORE_ORIGIN}/store/packages/${city}.rails`;
  const candidates = sameOrigin === remote ? [remote] : [sameOrigin, remote];
  for (const url of candidates) {
    try {
      const response = await fetch(url);
      if (!response.ok) continue;
      const text = await response.text();
      register_store_package(city, text);
      loadedPackages.add(city);
      return;
    } catch { /* try next source */ }
  }
}

self.onmessage = async ({data}) => {
  try {
    await init();
    const bytes = new Uint8Array(data.buffer);
    const needed = Array.from(detect_packages(bytes, data.name));
    if (needed.length) await Promise.all(needed.map(ensurePackage));
    const result = convert_map(bytes, data.name, data.mode || 'both', data.simplifyPaths !== false);
    self.postMessage({bytes:result.bytes, notes:result.notes}, [result.bytes.buffer]);
  } catch (error) { self.postMessage({error:String(error?.message || error)}); }
};
