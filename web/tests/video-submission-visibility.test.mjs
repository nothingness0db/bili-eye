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
const handlers = ['hideSelectedSubmission', 'restoreSubmission'];
const statements = ast.statements.filter(
	(node) => ts.isFunctionDeclaration(node) && handlers.includes(node.name?.text)
);
const { outputText } = ts.transpileModule(
	statements.map((node) => node.getText(ast)).join('\n') +
		`;globalThis.visibilityTest = {${handlers.join(',')},
		setSelected: (source) => { selectedSubmissionSource = source; },
		setSources: (sources) => { videoSources = sources; },
		isHiding: () => hidingSubmission};`,
	{ compilerOptions: { target: ts.ScriptTarget.ES2022 } }
);

function harness() {
	const hiddenRequests = [];
	const resets = [];
	const notifications = [];
	let reloads = 0;
	let navigatedTo = null;
	const store = {
		query: 'search',
		currentPage: 2,
		statusFilter: 'failed',
		validationFilter: 'normal',
		createdFrom: null,
		createdTo: null
	};
	const context = {
		selectedSubmissionSource: null,
		videoSources: null,
		hidingSubmission: false,
		$appStateStore: store,
		api: {
			setSubmissionHidden: async (id, request) => {
				hiddenRequests.push({ id, ...request });
				return { data: request.hidden };
			}
		},
		loadVideoSources: async () => {
			reloads += 1;
		},
		setAll: (...args) => resets.push(args),
		toast: {
			success: (message, options) => notifications.push({ kind: 'success', message, options }),
			error: (message, options) => notifications.push({ kind: 'error', message, options })
		},
		goto: (path) => {
			navigatedTo = path;
		},
		ToQuery: () => 'videos?query=search',
		console: { error() {} }
	};
	runInNewContext(outputText, context);
	return {
		test: context.visibilityTest,
		hiddenRequests,
		resets,
		notifications,
		get reloads() {
			return reloads;
		},
		get navigatedTo() {
			return navigatedTo;
		}
	};
}

test('hiding the selected submission persists it then clears only the source filter', async () => {
	const h = harness();
	h.test.setSelected({ id: 7, name: 'UP-7' });
	await h.test.hideSelectedSubmission();

	assert.deepEqual(h.hiddenRequests, [{ id: 7, hidden: true }]);
	assert.equal(h.reloads, 1);
	assert.deepEqual(h.resets, [['search', 0, null, 'failed', 'normal', null, null]]);
	assert.equal(h.navigatedTo, '/videos?query=search');
	assert.equal(h.test.isHiding(), false);
	assert.equal(h.notifications[0].message, '已永久隐藏');
});

test('restoring a hidden submission persists visibility and refreshes the source menu', async () => {
	const h = harness();
	h.test.setSources({ hidden_submission: [{ id: 7, name: 'UP-7' }] });
	await h.test.restoreSubmission('submission', '7');

	assert.deepEqual(h.hiddenRequests, [{ id: 7, hidden: false }]);
	assert.equal(h.reloads, 1);
	assert.equal(h.notifications[0].message, '已恢复');
	assert.match(h.notifications[0].options.description, /UP-7/);
});
