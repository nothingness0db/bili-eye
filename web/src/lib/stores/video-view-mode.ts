import { writable } from 'svelte/store';

export const VIDEO_VIEW_MODE_STORAGE_KEY = 'bili-eye:video-view-mode';

export const VIDEO_VIEW_MODES = [
	{ id: 'ledger', label: '台账' },
	{ id: 'cards', label: '卡片' },
	{ id: 'covers', label: '封面' }
] as const;

export type VideoViewMode = (typeof VIDEO_VIEW_MODES)[number]['id'];

export const DEFAULT_VIDEO_VIEW_MODE: VideoViewMode = 'cards';

export const videoViewMode = writable<VideoViewMode>(DEFAULT_VIDEO_VIEW_MODE);

function isVideoViewMode(value: string | null): value is VideoViewMode {
	return VIDEO_VIEW_MODES.some((mode) => mode.id === value);
}

export function setVideoViewMode(mode: VideoViewMode): void {
	videoViewMode.set(mode);
	if (typeof window === 'undefined') return;

	try {
		window.localStorage.setItem(VIDEO_VIEW_MODE_STORAGE_KEY, mode);
	} catch {
		// The view still changes when storage is unavailable.
	}
}

export function initializeVideoViewMode(): VideoViewMode {
	if (typeof window === 'undefined') return DEFAULT_VIDEO_VIEW_MODE;

	try {
		const stored = window.localStorage.getItem(VIDEO_VIEW_MODE_STORAGE_KEY);
		if (isVideoViewMode(stored)) {
			videoViewMode.set(stored);
			return stored;
		}
	} catch {
		// Fall back to the default below.
	}

	videoViewMode.set(DEFAULT_VIDEO_VIEW_MODE);
	return DEFAULT_VIDEO_VIEW_MODE;
}
