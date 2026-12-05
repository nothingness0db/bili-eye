import { writable } from 'svelte/store';

export const UI_THEME_STORAGE_KEY = 'bili-eye:ui-theme';

export const UI_THEME_OPTIONS = [
	{
		id: 'ink',
		label: 'Ink',
		description: '纸白与墨线',
		swatchClass: 'theme-swatch--ink'
	},
	{
		id: 'terrazzo',
		label: 'Terrazzo',
		description: '暖灰规格单',
		swatchClass: 'theme-swatch--terrazzo'
	},
	{
		id: 'vantage',
		label: 'Vantage',
		description: '蓝黑监测台',
		swatchClass: 'theme-swatch--vantage'
	}
] as const;

export type UiTheme = (typeof UI_THEME_OPTIONS)[number]['id'];

export const DEFAULT_UI_THEME: UiTheme = 'ink';

export const uiTheme = writable<UiTheme>(DEFAULT_UI_THEME);

function isUiTheme(value: string | null | undefined): value is UiTheme {
	return UI_THEME_OPTIONS.some((option) => option.id === value);
}

function getStorage(): Storage | null {
	if (typeof window === 'undefined') return null;

	try {
		return window.localStorage;
	} catch {
		return null;
	}
}

function syncDocumentTheme(theme: UiTheme): void {
	if (typeof document !== 'undefined') {
		document.documentElement.dataset.uiTheme = theme;
	}
}

export function applyUiTheme(theme: UiTheme): void {
	uiTheme.set(theme);
	syncDocumentTheme(theme);
}

export function setUiTheme(theme: UiTheme): void {
	applyUiTheme(theme);

	const storage = getStorage();
	if (!storage) return;

	try {
		storage.setItem(UI_THEME_STORAGE_KEY, theme);
	} catch {
		// Theme switching still works when storage is unavailable.
	}
}

export function initializeUiTheme(): UiTheme {
	const storage = getStorage();
	let theme: UiTheme = DEFAULT_UI_THEME;

	if (storage) {
		try {
			const storedTheme = storage.getItem(UI_THEME_STORAGE_KEY);
			if (isUiTheme(storedTheme)) {
				theme = storedTheme;
			}
		} catch {
			// Fall back to the DOM or default theme.
		}
	}

	if (theme === DEFAULT_UI_THEME && typeof document !== 'undefined') {
		const documentTheme = document.documentElement.dataset.uiTheme;
		if (isUiTheme(documentTheme)) {
			theme = documentTheme;
		}
	}

	applyUiTheme(theme);
	return theme;
}
