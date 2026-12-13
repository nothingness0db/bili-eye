import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { runInNewContext } from 'node:vm';
import ts from 'typescript';

const source = readFileSync(
	new URL('../src/routes/videos/+page.svelte', import.meta.url),
	'utf8'
).match(/<script lang="ts">([\s\S]*?)<\/script>/)[1];
const ast = ts.createSourceFile('page.ts', source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
const handlers = ['buildSourceOptions', 'selectSource', 'toggleSourceVisibility'];
const statements = ast.statements.filter(
	(node) => ts.isFunctionDeclaration(node) && handlers.includes(node.name?.text)
);
const api = readFileSync(new URL('../src/lib/api.ts', import.meta.url), 'utf8');
const apiAst = ts.createSourceFile('api.ts', api, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
const setHidden = apiAst.statements
	.find((node) => ts.isClassDeclaration(node) && node.name.text === 'ApiClient')
	.members.find((method) => method.name?.text === 'setVideoSourceHidden');
const { outputText } = ts.transpileModule(
	statements.map((node) => node.getText(ast)).join('\n') +
		`;const api = { put, ${setHidden.getText(apiAst)} };
		globalThis.visibilityTest = {${handlers.join(',')},
			options: () => buildSourceOptions(videoSources),
			isBusy: () => changingVisibility !== null
		};`,
	{ compilerOptions: { target: ts.ScriptTarget.ES2022 } }
);

const types = ['submission', 'collection', 'favorite', 'watch_later'];

function harness(type, { put, goto } = {}) {
	const requests = [];
	const navigations = [];
	const notifications = [];
	let reloads = 0;
	const store = {
		videoSource: { type, id: '7' },
		query: 'search',
		currentPage: 2,
		statusFilter: 'failed',
		validationFilter: 'normal',
		createdFrom: '2026-01-02',
		createdTo: '2026-10-22'
	};
	const context = {
		VIDEO_SOURCES: types.map((type) => ({ type, title: type })),
		mounted: true,
		videoSources: Object.fromEntries(
			types.flatMap((key) => [
				[key, [{ id: 7, name: '同名来源' }]],
				[`hidden_${key}`, []]
			])
		),
		changingVisibility: null,
		$appStateStore: store,
		put: async (path, body) => {
			requests.push([path, body.hidden]);
			if (put) await put();
			return { data: body.hidden };
		},
		reloadVideos: async () => {
			reloads += 1;
		},
		toast: {
			success: (message) => notifications.push(['success', message]),
			error: (message) => notifications.push(['error', message])
		},
		goto: async (path, options) => {
			navigations.push([JSON.parse(path.slice(1)), options?.replaceState]);
			if (goto) await goto();
		},
		ToQuery: JSON.stringify
	};
	runInNewContext(outputText, context);
	return {
		...context.visibilityTest,
		requests,
		navigations,
		notifications,
		store,
		get reloads() {
			return reloads;
		}
	};
}

for (const type of types) {
	test(`${type}: hide only this source, preserve the other filters and reload on restore`, async () => {
		const h = harness(type);
		const option = () => h.options().find((source) => source.type === type);
		const url = `/video-sources/${type === 'watch_later' ? type : type + 's'}/7/hidden`;
		await h.toggleSourceVisibility(option());
		assert.deepEqual(h.requests, [[url, true]]);
		assert.deepEqual(h.navigations, [[{ ...h.store, videoSource: null, currentPage: 0 }, true]]);
		assert.equal(option().hidden, true);
		assert.equal(h.options().filter((item) => !item.hidden).length, 3);
		assert.equal(h.isBusy(), false);
		assert.deepEqual(h.notifications[0], ['success', '已从视频页隐藏']);
		await h.toggleSourceVisibility(option());
		assert.deepEqual(h.requests[1], [url, false]);
		assert.equal(option().hidden, false);
		assert.equal(h.reloads, 1);
		assert.deepEqual(h.notifications[1], ['success', '已恢复显示']);
	});
}

test('a failed save leaves the source visible, selected and ready for retry', async () => {
	const h = harness('submission', {
		put: async () => {
			throw new Error('offline');
		}
	});
	await h.toggleSourceVisibility(h.options()[0]);
	assert.equal(h.options()[0].hidden, false);
	assert.equal(h.isBusy(), false);
	assert.equal(h.navigations.length, 0);
	assert.deepEqual(h.notifications, [['error', '隐藏失败']]);
});

test('double click is ignored and a newer filter survives a delayed PUT', async () => {
	let release;
	const h = harness('submission', {
		put: () =>
			new Promise((resolve) => {
				release = resolve;
			})
	});
	const source = h.options()[0];
	const pending = h.toggleSourceVisibility(source);
	assert.equal(h.isBusy(), true);
	await h.toggleSourceVisibility(source);
	h.store.videoSource = { type: 'collection', id: '7' };
	release();
	await pending;
	assert.equal(h.requests.length, 1);
	assert.equal(h.navigations.length, 0);
	assert.equal(h.reloads, 1);
	assert.equal(h.options()[0].hidden, true);
});

test('a navigation failure after a successful hide reloads without a false failure', async () => {
	const h = harness('submission', {
		goto: async () => {
			throw new Error('navigation');
		}
	});
	await h.toggleSourceVisibility(h.options()[0]);
	assert.equal(h.reloads, 1);
	assert.equal(h.options()[0].hidden, true);
	assert.deepEqual(h.notifications, [['success', '已从视频页隐藏']]);
});

test('selecting or clearing a source preserves search, status, validity and date filters', async () => {
	const h = harness('submission');
	await h.selectSource(h.options()[1]);
	await h.selectSource(null);
	assert.deepEqual(
		h.navigations.map(([state]) => state),
		[
			{ ...h.store, currentPage: 0, videoSource: { type: 'collection', id: '7' } },
			{ ...h.store, currentPage: 0, videoSource: null }
		]
	);
});
