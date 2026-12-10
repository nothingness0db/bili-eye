import fs from 'node:fs/promises';
import path from 'node:path';
import process from 'node:process';
import { chromium } from 'playwright-core';

const baseUrl = process.env.BILI_EYE_DEMO_URL ?? 'http://127.0.0.1:5173';
const mode = process.argv[2] ?? 'configure';
const screenshotsDir = path.resolve('..', 'docs', 'assets');
const chromePath =
	process.env.BILI_EYE_CHROME_PATH ?? 'C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe';

const sources = [
	{ tab: '收藏夹', key: 'favorite', disabledOption: '保存标题' },
	{ tab: '合集 / 列表', key: 'collection', disabledOption: '保存简介' },
	{ tab: '用户投稿', key: 'submission', disabledOption: '保存视频数据快照' },
	{ tab: '稍后再看', key: 'watch_later', disabledOption: '保存字幕' }
];

const allOptions = [
	'保存视频文件',
	'保存封面',
	'保存标题',
	'保存简介',
	'保存视频数据快照',
	'保存UP 主头像',
	'保存UP 主信息',
	'保存弹幕',
	'保存字幕'
];

await fs.mkdir(screenshotsDir, { recursive: true });

const browser = await chromium.launch({
	executablePath: chromePath,
	headless: true
});
const context = await browser.newContext({ viewport: { width: 1440, height: 900 } });
const page = await context.newPage();
const errors = [];
page.on('console', (message) => {
	if (message.type() === 'error') errors.push(`console: ${message.text()}`);
});
page.on('pageerror', (error) => errors.push(`pageerror: ${error.message}`));

async function setViewport(width, height) {
	await page.setViewportSize({ width, height });
	await page.waitForTimeout(150);
}

async function assertNoHorizontalOverflow(label) {
	const metrics = await page.evaluate(() => ({
		innerWidth: window.innerWidth,
		documentWidth: document.documentElement.scrollWidth,
		bodyWidth: document.body.scrollWidth
	}));
	if (
		metrics.documentWidth > metrics.innerWidth + 1 ||
		metrics.bodyWidth > metrics.innerWidth + 1
	) {
		throw new Error(`${label} horizontal overflow: ${JSON.stringify(metrics)}`);
	}
	return metrics;
}

async function assertOperatorOuterHeight() {
	const metrics = await page.evaluate(() => ({
		innerHeight: window.innerHeight,
		documentHeight: document.documentElement.scrollHeight,
		bodyHeight: document.body.scrollHeight
	}));
	if (
		metrics.documentHeight > metrics.innerHeight + 1 ||
		metrics.bodyHeight > metrics.innerHeight + 1
	) {
		throw new Error(`operator outer scroll: ${JSON.stringify(metrics)}`);
	}
	return metrics;
}

async function setSwitch(dialog, name, checked) {
	const toggle = dialog.getByRole('switch', { name });
	await toggle.waitFor();
	const current = (await toggle.getAttribute('aria-checked')) === 'true';
	if (current !== checked) await toggle.click();
}

async function openFirstSource(tab) {
	await page.getByRole('tab', { name: tab, exact: true }).click();
	const mobileEdit = page.locator('button[aria-label="编辑"]:visible').first();
	if ((await mobileEdit.count()) > 0) {
		await mobileEdit.click();
		const dialog = page.getByRole('dialog');
		await dialog.waitFor();
		return dialog;
	}
	const row = page.locator('table tbody tr:visible').first();
	await row.waitFor();
	await row.locator('button[data-slot="button"]').first().dispatchEvent('click');
	const dialog = page.getByRole('dialog');
	await dialog.waitFor();
	return dialog;
}

async function closeDialog(dialog) {
	await dialog.getByRole('button', { name: '取消', exact: true }).click();
	await dialog.waitFor({ state: 'hidden' });
}

async function verifySource(source, screenshot = false) {
	await page.goto(`${baseUrl}/video-sources`, { waitUntil: 'networkidle' });
	const dialog = await openFirstSource(source.tab);
	for (const option of allOptions) {
		const expected = option !== source.disabledOption;
		const actual =
			(await dialog.getByRole('switch', { name: option }).getAttribute('aria-checked')) === 'true';
		if (actual !== expected) {
			throw new Error(`${source.key}: ${option} expected ${expected}, got ${actual}`);
		}
	}
	if (screenshot) {
		await page.waitForTimeout(350);
		await page.screenshot({
			path: path.join(screenshotsDir, 'video-source-save-options-1440x900.png')
		});
	}
	await closeDialog(dialog);
}

async function configureSources() {
	for (const source of sources) {
		await page.goto(`${baseUrl}/video-sources`, { waitUntil: 'networkidle' });
		const dialog = await openFirstSource(source.tab);
		for (const option of allOptions) {
			await setSwitch(dialog, option, option !== source.disabledOption);
		}
		await dialog.getByRole('button', { name: '保存', exact: true }).click();
		await dialog.waitFor({ state: 'hidden' });
	}
	for (const [index, source] of sources.entries()) {
		await verifySource(source, index === 0);
	}
}

await page.goto(`${baseUrl}/video-sources`, { waitUntil: 'networkidle' });

if (mode === 'configure') {
	await configureSources();
} else if (mode === 'verify') {
	for (const [index, source] of sources.entries()) await verifySource(source, index === 0);
} else {
	throw new Error(`unknown mode: ${mode}`);
}

await setViewport(1440, 900);
await page.goto(`${baseUrl}/video-sources`, { waitUntil: 'networkidle' });
await page.getByRole('tab', { name: '收藏夹', exact: true }).click();
const desktopMetrics = await assertNoHorizontalOverflow('video sources 1440x900');
await page.screenshot({ path: path.join(screenshotsDir, 'video-sources-1440x900.png') });

await setViewport(1280, 800);
await page.reload({ waitUntil: 'networkidle' });
const compactMetrics = await assertNoHorizontalOverflow('video sources 1280x800');
await page.screenshot({ path: path.join(screenshotsDir, 'video-sources-1280x800.png') });
let dialog = await openFirstSource('收藏夹');
await assertNoHorizontalOverflow('video source dialog 1280x800');
await page.waitForTimeout(350);
await page.screenshot({
	path: path.join(screenshotsDir, 'video-source-save-options-1280x800.png')
});
await closeDialog(dialog);

await setViewport(390, 844);
await page.reload({ waitUntil: 'networkidle' });
const mobileMetrics = await assertNoHorizontalOverflow('video sources mobile');
await page.screenshot({
	path: path.join(screenshotsDir, 'video-sources-mobile.png'),
	fullPage: true
});
dialog = await openFirstSource('收藏夹');
await assertNoHorizontalOverflow('video source dialog mobile');
await page.waitForTimeout(350);
await page.screenshot({
	path: path.join(screenshotsDir, 'video-source-save-options-mobile.png'),
	fullPage: false
});
await closeDialog(dialog);

const operatorRuns = [];
for (const viewport of [
	{ name: '1440x900', width: 1440, height: 900 },
	{ name: '1280x800', width: 1280, height: 800 },
	{ name: 'mobile', width: 390, height: 844 }
]) {
	await setViewport(viewport.width, viewport.height);
	await page.goto(`${baseUrl}/operator?conversation=990070001`, { waitUntil: 'networkidle' });
	const horizontal = await assertNoHorizontalOverflow(`operator ${viewport.name}`);
	const vertical = await assertOperatorOuterHeight();
	await page.screenshot({
		path: path.join(screenshotsDir, `operator-save-options-${viewport.name}.png`),
		fullPage: false
	});
	operatorRuns.push({ viewport: viewport.name, horizontal, vertical });
}

if (errors.length > 0) {
	throw new Error(`browser errors:\n${errors.join('\n')}`);
}

console.log(
	JSON.stringify(
		{
			mode,
			saved: sources.map((source) => ({
				source: source.key,
				disabledOption: source.disabledOption
			})),
			videoSources: {
				desktop: desktopMetrics,
				compact: compactMetrics,
				mobile: mobileMetrics
			},
			operator: operatorRuns,
			errors
		},
		null,
		2
	)
);

await browser.close();
