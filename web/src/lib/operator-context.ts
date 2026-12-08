import { page } from '$app/state';

export function currentOperatorContext(): Record<string, unknown> {
	const query = Object.fromEntries(page.url.searchParams.entries());
	return {
		pathname: page.url.pathname,
		query,
		sourceId: numericQuery('source'),
		videoId: numericQuery('video'),
		bvid: query.bvid ?? null,
		selectedFolderId: numericQuery('folder')
	};
}

function numericQuery(key: string): number | null {
	const raw = page.url.searchParams.get(key);
	if (!raw) return null;
	const value = Number(raw);
	return Number.isSafeInteger(value) ? value : null;
}
