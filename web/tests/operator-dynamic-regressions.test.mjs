import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { runInNewContext } from 'node:vm';
import ts from 'typescript';

// Run the component's real handlers against deterministic API responses, without a live account.
function handlers(path, names, state) {
	const text = readFileSync(new URL('../src/' + path, import.meta.url), 'utf8');
	const script = text.match(/<script[^>]*>([\s\S]*?)<\/script>/)[1];
	const source = ts.createSourceFile('page.ts', script, ts.ScriptTarget.Latest, true);
	const functions = source.statements
		.filter((node) => ts.isFunctionDeclaration(node) && names.includes(node.name.text))
		.map((node) => node.getText(source));
	assert.equal(functions.length, names.length);
	const js = ts.transpileModule(functions.join('\n'), {
		compilerOptions: { target: ts.ScriptTarget.ES2022 }
	}).outputText;
	runInNewContext(js, state);
	return state;
}

const detail = 'routes/dynamic-sources/[id]/+page.svelte';
const operator = 'routes/operator/+page.svelte';

test('failed deleted filter keeps the visible page; retry commits filter and rows together', async () => {
	let fail = true;
	const s = handlers(detail, ['loadDynamicPage', 'setDeletedFilter'], {
		loading: false,
		sourceId: 11,
		dynamicPage: 2,
		dynamicPageSize: 20,
		dataSequence: 0,
		dynamics: ['old'],
		showDeletedOnly: false,
		retryQuery: null,
		dynamicTotalCount: 60,
		sourceEnabled: true,
		canSyncReplies: true,
		persistView() {},
		tick: async () => {},
		document: {
			getElementById() {
				return null;
			}
		},
		toast: { error() {} },
		api: {
			async getDynamicSourceDynamics(source, page, size, valid) {
				assert.deepEqual([source, page, size, valid], [11, 0, 20, false]);
				if (fail) throw new Error('offline');
				return {
					data: { dynamics: ['deleted'], totalCount: 1, sourceEnabled: true, syncReply: false }
				};
			}
		}
	});
	await s.setDeletedFilter(true);
	assert.equal(s.dynamicPage, 2);
	assert.equal(s.showDeletedOnly, false);
	assert.deepEqual(s.dynamics, ['old']);
	assert.equal(s.retryQuery.deleted, true);
	fail = false;
	await s.loadDynamicPage(s.retryQuery.page, s.retryQuery.deleted);
	assert.equal(s.dynamicPage, 0);
	assert.equal(s.showDeletedOnly, true);
	assert.equal(s.retryQuery, null);
	assert.equal(s.canSyncReplies, false);
	assert.deepEqual(s.dynamics, ['deleted']);
});

test('archive detail distinguishes missing stats from a measured zero', () => {
	const s = handlers('lib/components/dynamic-detail-dialog.svelte', ['statCount'], {});
	assert.equal(s.statCount(null, 'comment'), '未采集');
	assert.equal(s.statCount({}, 'comment'), '未采集');
	assert.equal(s.statCount({ comment: { count: 0 } }, 'comment'), 0);
});

test('approval sends the visible selection and the explicitly chosen folder', async () => {
	let sent;
	const s = handlers(operator, ['decideApproval', 'toggleCandidate'], {
		selectedIds: [10, 11],
		pendingApproval: { id: 7 },
		canApprove: true,
		selectedFolderId: 55,
		actionBusy: false,
		applyDetail() {},
		refreshBootstrap: async () => {},
		toast: { success() {} },
		api: {
			async decideOperatorApproval(...args) {
				sent = JSON.stringify(args);
				return { data: {} };
			}
		}
	});
	s.toggleCandidate({ id: 11, aid: 30 });
	await s.decideApproval(true);
	assert.deepEqual(JSON.parse(sent), [7, true, [10], 55]);
	s.pendingApproval = null;
	s.toggleCandidate({ id: 11, aid: 30 });
	assert.deepEqual(Array.from(s.selectedIds), [10]);
});

test('a failed write inside a successful HTTP response never shows a success toast', async () => {
	const notices = [];
	const s = handlers(operator, ['executeTask'], {
		active: { task: { id: 13 } },
		approved: { id: 7 },
		canExecute: true,
		actionBusy: false,
		applyDetail() {},
		refreshBootstrap: async () => {},
		errorMessage: (e) => e.message,
		toast: {
			success: () => notices.push('success'),
			error: (title, options) => notices.push(options.description)
		},
		api: {
			async executeOperatorTask(task, approval) {
				assert.deepEqual([task, approval], [13, 7]);
				return {
					data: {
						task: { status: 'failed' },
						runs: [{ status: 'failed', message: '已确认 5/6 条' }]
					}
				};
			}
		}
	});
	await s.executeTask();
	assert.deepEqual(notices, ['已确认 5/6 条']);
});

test('sources stay with the reply, not conversation-wide ordering', () => {
	const s = handlers(operator, ['sourcesFor', 'toggleSource'], {
		selectedSources: [],
		toast: { error() {} }
	});
	const ref = s.sourcesFor({ metadata: { sources: [{ bvid: 'BV001' }], accounts: [{ mid: 12 }] } });
	assert.equal(ref.accounts[0].mid, 12);
	assert.equal(ref.videos.length, 1);
	s.toggleSource(9, ref.videos[0].bvid);
	assert.equal(s.selectedSources[0].messageId, 9);
	assert.equal(s.selectedSources[0].bvid, 'BV001');
});
