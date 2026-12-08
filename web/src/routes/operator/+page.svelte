<script lang="ts">
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import api from '$lib/api';
	import { currentOperatorContext } from '$lib/operator-context';
	import { setBreadcrumb } from '$lib/stores/breadcrumb';
	import * as Sheet from '$lib/components/ui/sheet/index.js';
	import type {
		ApiError,
		FavoriteFolder,
		OperatorArtifact,
		OperatorBootstrap,
		OperatorCandidate,
		OperatorConversationDetail,
		OperatorRun
	} from '$lib/types';
	import { toast } from 'svelte-sonner';
	import BotIcon from '@lucide/svelte/icons/bot';
	import CheckIcon from '@lucide/svelte/icons/check';
	import ChevronRightIcon from '@lucide/svelte/icons/chevron-right';
	import CircleAlertIcon from '@lucide/svelte/icons/circle-alert';
	import Clock3Icon from '@lucide/svelte/icons/clock-3';
	import FolderHeartIcon from '@lucide/svelte/icons/folder-heart';
	import HistoryIcon from '@lucide/svelte/icons/history';
	import LoaderCircleIcon from '@lucide/svelte/icons/loader-circle';
	import MessageSquarePlusIcon from '@lucide/svelte/icons/message-square-plus';
	import ListChecksIcon from '@lucide/svelte/icons/list-checks';
	import PanelLeftIcon from '@lucide/svelte/icons/panel-left';
	import PlayIcon from '@lucide/svelte/icons/play';
	import PlusIcon from '@lucide/svelte/icons/plus';
	import RefreshCwIcon from '@lucide/svelte/icons/refresh-cw';
	import SearchIcon from '@lucide/svelte/icons/search';
	import SendIcon from '@lucide/svelte/icons/send';
	import ShieldCheckIcon from '@lucide/svelte/icons/shield-check';
	import SparklesIcon from '@lucide/svelte/icons/sparkles';
	import SquareIcon from '@lucide/svelte/icons/square';
	import XIcon from '@lucide/svelte/icons/x';

	let bootstrap = $state<OperatorBootstrap | null>(null);
	let active = $state<OperatorConversationDetail | null>(null);
	let loading = $state(true);
	let sending = $state(false);
	let actionBusy = $state(false);
	let draft = $state('');
	let conversationFilter = $state('');
	let selectedIds = $state<number[]>([]);
	let folderOptions = $state<FavoriteFolder[]>([]);
	let selectedFolderId = $state<number | null>(null);
	let newFolderName = $state('');
	let historySheetOpen = $state(false);
	let resultsSheetOpen = $state(false);
	let chatScroll: HTMLDivElement;

	const pendingApproval = $derived(
		active?.approvals.find((approval) => approval.status === 'pending') ?? null
	);
	const latestRun = $derived(active?.runs[0] ?? null);
	const visibleConversations = $derived(
		(bootstrap?.conversations ?? []).filter((conversation) =>
			conversation.title.toLowerCase().includes(conversationFilter.toLowerCase())
		)
	);
	const activeTasks = $derived(
		(bootstrap?.tasks ?? []).filter(
			(task) => task.status !== 'draft' || task.conversationId === active?.conversation.id
		)
	);
	onMount(() => {
		setBreadcrumb([{ label: '快捷操作' }]);
		void initialize();
	});

	async function initialize() {
		loading = true;
		try {
			bootstrap = (await api.getOperatorBootstrap()).data;
			await loadFolders();
			const requested = Number(page.url.searchParams.get('conversation'));
			if (requested) {
				await openConversation(requested);
			} else if (bootstrap.conversations[0]) {
				await openConversation(bootstrap.conversations[0].id);
			}
		} catch (error) {
			toast.error('加载 Operator 失败', { description: errorMessage(error) });
		} finally {
			loading = false;
		}
	}

	async function refreshBootstrap() {
		bootstrap = (await api.getOperatorBootstrap()).data;
	}

	async function openConversation(id: number) {
		const detail = await api.getOperatorConversation(id);
		applyDetail(detail.data);
		if (page.url.searchParams.get('conversation') !== String(id)) {
			await goto(`/operator?conversation=${id}`, { replaceState: true, noScroll: true });
		}
		queueMicrotask(() => {
			if (chatScroll) chatScroll.scrollTop = chatScroll.scrollHeight;
		});
	}

	function applyDetail(detail: OperatorConversationDetail) {
		active = detail;
		selectedIds = detail.candidates
			.filter((candidate) => candidate.selected)
			.map((candidate) => candidate.id);
		selectedFolderId = detail.task?.folderId ?? null;
		const conversation = bootstrap?.conversations.find(
			(item) => item.id === detail.conversation.id
		);
		if (conversation) Object.assign(conversation, detail.conversation);
	}

	async function createConversation() {
		actionBusy = true;
		try {
			const detail = await api.createOperatorConversation({
				context: currentOperatorContext()
			});
			bootstrap = (await api.getOperatorBootstrap()).data;
			applyDetail(detail.data);
			await goto(`/operator?conversation=${detail.data.conversation.id}`, { replaceState: true });
		} catch (error) {
			toast.error('创建对话失败', { description: errorMessage(error) });
		} finally {
			actionBusy = false;
		}
	}

	async function sendMessage() {
		if (!active || !draft.trim() || sending) return;
		if (!bootstrap?.sidecar.available) {
			toast.error('Operator sidecar 未配置');
			return;
		}
		sending = true;
		const content = draft.trim();
		draft = '';
		try {
			const context = taskContext();
			const detail = await api.sendOperatorMessage(active.conversation.id, { content, context });
			applyDetail(detail.data);
			await refreshBootstrap();
			queueMicrotask(() => {
				if (chatScroll) chatScroll.scrollTop = chatScroll.scrollHeight;
			});
		} catch (error) {
			draft = content;
			toast.error('Operator 运行失败', { description: errorMessage(error) });
		} finally {
			sending = false;
		}
	}

	async function compactConversation() {
		if (!active) return;
		actionBusy = true;
		try {
			const detail = await api.compactOperatorConversation(active.conversation.id);
			applyDetail(detail.data);
			toast.success('长对话已压缩');
		} catch (error) {
			toast.error('压缩失败', { description: errorMessage(error) });
		} finally {
			actionBusy = false;
		}
	}

	async function runPreview() {
		if (!active?.task) return;
		actionBusy = true;
		try {
			await saveCandidateSelection(false);
			const detail = await api.runOperatorTask(active.task.id);
			applyDetail(detail.data);
			await refreshBootstrap();
			toast.success('候选预览已更新');
		} catch (error) {
			toast.error('运行预览失败', { description: errorMessage(error) });
		} finally {
			actionBusy = false;
		}
	}

	async function decideApproval(approved: boolean) {
		if (!pendingApproval) return;
		actionBusy = true;
		try {
			const detail = await api.decideOperatorApproval(pendingApproval.id, approved);
			applyDetail(detail.data);
			await refreshBootstrap();
			toast.success(approved ? '审批已通过' : '审批已拒绝');
		} catch (error) {
			toast.error('审批失败', { description: errorMessage(error) });
		} finally {
			actionBusy = false;
		}
	}

	async function executeTask() {
		if (!active?.task) return;
		actionBusy = true;
		try {
			const detail = await api.executeOperatorTask(active.task.id);
			applyDetail(detail.data);
			await refreshBootstrap();
			toast.success(
				detail.data.sidecar.source === 'offline_fixture' ? '演示写入已完成' : '收藏变更已执行'
			);
		} catch (error) {
			toast.error('执行收藏变更失败', { description: errorMessage(error) });
		} finally {
			actionBusy = false;
		}
	}

	async function saveCandidateSelection(showToast = true) {
		if (!active?.task) return;
		const detail = await api.selectOperatorCandidates(active.task.id, selectedIds);
		applyDetail(detail.data);
		if (showToast) toast.success('已保存候选选择');
	}

	function toggleCandidate(candidate: OperatorCandidate) {
		selectedIds = selectedIds.includes(candidate.id)
			? selectedIds.filter((id) => id !== candidate.id)
			: [...selectedIds, candidate.id];
	}

	function toggleAllCandidates() {
		if (!active) return;
		selectedIds =
			selectedIds.length === active.candidates.length
				? []
				: active.candidates.map((candidate) => candidate.id);
	}

	async function loadFolders() {
		try {
			folderOptions = (await api.getOperatorFavoriteFolders()).data;
			if (selectedFolderId === null && folderOptions[0]) selectedFolderId = folderOptions[0].id;
		} catch {
			folderOptions = [];
		}
	}

	async function createFolder() {
		const name = newFolderName.trim();
		if (!name) return;
		actionBusy = true;
		try {
			const folder = await api.createOperatorFavoriteFolder(name);
			newFolderName = '';
			await loadFolders();
			selectedFolderId = folder.data.id;
			toast.success('收藏夹已创建');
		} catch (error) {
			toast.error('创建收藏夹失败', { description: errorMessage(error) });
		} finally {
			actionBusy = false;
		}
	}

	function taskContext(): Record<string, unknown> {
		const selectedFolder = folderOptions.find((folder) => folder.id === selectedFolderId);
		return {
			...currentOperatorContext(),
			selectedFolderId,
			selectedFolderName: selectedFolder?.name ?? active?.task?.folderName ?? null
		};
	}

	function taskStatusLabel(status: string): string {
		const map: Record<string, string> = {
			draft: '草案',
			ready: '可预览',
			running: '运行中',
			waiting_for_user: '待补充',
			waiting_for_approval: '待审批',
			approved: '已批准',
			completed: '已完成',
			failed: '失败'
		};
		return map[status] ?? status;
	}

	function runStateLabel(run: OperatorRun | null): string {
		if (!run) return '尚未运行';
		if (run.riskState === 'cooldown') return '风控冷却';
		return taskStatusLabel(run.status);
	}

	function artifactTools(artifact: OperatorArtifact): Array<Record<string, unknown>> {
		const content = artifact.content as { tools?: Array<Record<string, unknown>> } | null;
		return content?.tools ?? [];
	}

	function formatTime(value: string): string {
		const date = new Date(value);
		if (Number.isNaN(date.getTime())) return '—';
		return new Intl.DateTimeFormat('zh-CN', {
			month: '2-digit',
			day: '2-digit',
			hour: '2-digit',
			minute: '2-digit'
		}).format(date);
	}

	function errorMessage(error: unknown): string {
		return (error as ApiError)?.message ?? '未知错误';
	}
</script>

<svelte:head>
	<title>快捷操作 - Bili Eye</title>
</svelte:head>

<div class="operator-workbench">
	<header class="operator-head">
		<div class="operator-head__title">
			<BotIcon />
			<h1>快捷操作</h1>
		</div>
		<div class="operator-head__status">
			{#if bootstrap?.sidecar.available}
				<span class="status-dot status-dot--ready"></span>
				<span>{bootstrap.sidecar.provider}</span>
				<code>{bootstrap.sidecar.model}</code>
			{:else}
				<span class="status-dot status-dot--offline"></span>
				<span>Sidecar 不可用</span>
			{/if}
			{#if (bootstrap?.riskCooldownSeconds ?? 0) > 0}
				<span class="operator-chip operator-chip--danger">
					冷却 {bootstrap?.riskCooldownSeconds}s
				</span>
			{/if}
		</div>
	</header>

	{#if !bootstrap?.sidecar.available}
		<div class="operator-unavailable">
			<CircleAlertIcon />
			<div>
				<strong>快捷操作不可用</strong>
				<p>{bootstrap?.sidecar.reason ?? '正在检查本地 sidecar 配置。'}</p>
				<p>
					Eta provider 未发现。已探测 Eta agentd 的 provider/session RPC；当前协议没有 llm chat
					RPC， 因此适配层直接读取本地 provider 配置，且不会暴露 API key。
				</p>
			</div>
		</div>
	{/if}

	<div class="operator-grid" aria-busy={loading || actionBusy}>
		<aside class="operator-rail operator-rail--history">
			<div class="operator-rail__head">
				<div>
					<span class="operator-section-label">任务</span>
					<strong>{activeTasks.length}</strong>
				</div>
				<button
					class="icon-action"
					type="button"
					title="新建对话"
					disabled={actionBusy}
					onclick={createConversation}
				>
					<MessageSquarePlusIcon />
				</button>
			</div>

			<div class="operator-search">
				<SearchIcon />
				<input
					bind:value={conversationFilter}
					placeholder="搜索历史"
					onkeydown={(event) => event.key === 'Enter' && initialize()}
				/>
			</div>

			<div class="operator-history-body">
				<div class="task-stack">
					{#each activeTasks.slice(0, 12) as task (task.id)}
						<button
							type="button"
							class="task-row"
							class:is-active={task.id === active?.task?.id}
							onclick={() => task.conversationId && openConversation(task.conversationId)}
						>
							<span class="task-row__status task-row__status--{task.status}"></span>
							<span class="task-row__body">
								<strong>{task.title}</strong>
								<small>{taskStatusLabel(task.status)} · {task.mode}</small>
							</span>
							<ChevronRightIcon />
						</button>
					{:else}
						<div class="operator-empty">暂无任务</div>
					{/each}
				</div>

				<div class="operator-rail__subhead">
					<span class="operator-section-label">长对话</span>
					<HistoryIcon />
				</div>
				<div class="conversation-stack">
					{#each visibleConversations as conversation (conversation.id)}
						<button
							type="button"
							class="conversation-row"
							class:is-active={conversation.id === active?.conversation.id}
							onclick={() => openConversation(conversation.id)}
						>
							<span>{conversation.title}</span>
							<small>{formatTime(conversation.updatedAt)}</small>
						</button>
					{/each}
				</div>
			</div>
		</aside>

		<section class="operator-dialogue">
			<div class="operator-dialogue__head">
				<div>
					<span class="operator-section-label">对话</span>
					<h2>{active?.conversation.title ?? '新建维护任务'}</h2>
				</div>
				<div class="operator-dialogue__actions">
					<button
						class="icon-action operator-mobile-action"
						type="button"
						title="任务与对话"
						onclick={() => (historySheetOpen = true)}
					>
						<PanelLeftIcon />
					</button>
					<button
						class="icon-action operator-mobile-action"
						type="button"
						title="运行结果"
						onclick={() => (resultsSheetOpen = true)}
					>
						<ListChecksIcon />
					</button>
					{#if active}
						<button
							class="text-action"
							type="button"
							disabled={actionBusy}
							onclick={compactConversation}
						>
							压缩上下文
						</button>
					{/if}
				</div>
			</div>

			<div class="chat-stream" bind:this={chatScroll}>
				{#if active}
					{#each active.messages as message (message.id)}
						<article class="chat-message chat-message--{message.role}">
							<span class="chat-message__role">
								{message.role === 'user' ? '你' : 'Operator'}
							</span>
							<p>{message.content}</p>
							<time>{formatTime(message.createdAt)}</time>
						</article>
					{:else}
						<div class="operator-empty operator-empty--center">
							<SparklesIcon />
							<p>描述一次检索、分析或收藏维护</p>
						</div>
					{/each}
				{:else if loading}
					<div class="operator-loading"><LoaderCircleIcon class="spin" /> 加载 Operator</div>
				{:else}
					<div class="operator-empty operator-empty--center">
						<BotIcon />
						<p>先新建一个对话</p>
						<button class="text-action" type="button" onclick={createConversation}>新建对话</button>
					</div>
				{/if}
			</div>

			<div class="operator-composer">
				<div class="composer-context">
					<label>
						<FolderHeartIcon />
						<select bind:value={selectedFolderId} disabled={!folderOptions.length}>
							<option value={null}>选择现有收藏夹</option>
							{#each folderOptions as folder (folder.id)}
								<option value={folder.id}>{folder.name} · {folder.mediaCount}</option>
							{/each}
						</select>
					</label>
					<div class="composer-new-folder">
						<input bind:value={newFolderName} placeholder="新收藏夹" />
						<button
							type="button"
							title="创建收藏夹"
							disabled={!newFolderName.trim() || actionBusy}
							onclick={createFolder}
						>
							<PlusIcon />
						</button>
					</div>
					<button class="icon-action" type="button" title="刷新收藏夹" onclick={loadFolders}>
						<RefreshCwIcon />
					</button>
				</div>
				<textarea
					bind:value={draft}
					rows="3"
					placeholder="例如：把 990100001 收藏夹里命中“配置”的失效视频取消收藏"
					disabled={!active || !bootstrap?.sidecar.available || sending}
					onkeydown={(event) => {
						if ((event.ctrlKey || event.metaKey) && event.key === 'Enter') sendMessage();
					}}></textarea>
				<div class="operator-composer__actions">
					<span>{draft.length}/2000</span>
					<button
						type="button"
						class="send-button"
						disabled={!active || !draft.trim() || sending || !bootstrap?.sidecar.available}
						onclick={sendMessage}
					>
						{#if sending}
							<LoaderCircleIcon class="spin" />
						{:else}
							<SendIcon />
						{/if}
						发送
					</button>
				</div>
			</div>
		</section>

		<aside class="operator-rail operator-rail--results">
			<div class="operator-rail__head">
				<div>
					<span class="operator-section-label">结果</span>
					<strong>{latestRun ? runStateLabel(latestRun) : '待运行'}</strong>
				</div>
				<ShieldCheckIcon />
			</div>

			{#if active?.task}
				<div class="task-summary">
					<div>
						<span>模式</span>
						<strong>{active.task.mode}</strong>
					</div>
					<div>
						<span>动作</span>
						<strong>{String(active.plan?.favoriteAction ?? 'none')}</strong>
					</div>
					<div>
						<span>目标</span>
						<strong>{active.task.folderName ?? active.task.folderId ?? '—'}</strong>
					</div>
					<div>
						<span>候选</span>
						<strong>{active.candidates.length}</strong>
					</div>
				</div>

				{#if latestRun}
					<div class="run-meter">
						<div class="run-meter__head">
							<span>{latestRun.phase}</span>
							<strong>{latestRun.current}/{latestRun.total || '—'}</strong>
						</div>
						<div class="run-meter__track">
							<span
								style:width="{(latestRun.total ? latestRun.current / latestRun.total : 0.04) *
									100}%"
							></span>
						</div>
						<p>{latestRun.message}</p>
					</div>
				{/if}

				<div class="result-actions">
					{#if ['ready', 'completed', 'failed', 'waiting_for_user'].includes(active.task.status)}
						<button type="button" class="primary-action" disabled={actionBusy} onclick={runPreview}>
							<PlayIcon />
							运行预览
						</button>
					{/if}
					{#if pendingApproval}
						<button
							type="button"
							class="primary-action"
							disabled={actionBusy}
							onclick={() => decideApproval(true)}
						>
							<CheckIcon />
							批准候选
						</button>
						<button
							type="button"
							class="secondary-action"
							disabled={actionBusy}
							onclick={() => decideApproval(false)}
						>
							<XIcon />
							拒绝
						</button>
					{/if}
					{#if active.task.status === 'approved'}
						<button type="button" class="danger-action" disabled={actionBusy} onclick={executeTask}>
							<ShieldCheckIcon />
							执行 {selectedIds.length} 条
						</button>
					{/if}
				</div>
			{:else}
				<div class="operator-empty">计划生成后显示规则、运行与候选</div>
			{/if}

			{#if active?.rules.length}
				<section class="result-section">
					<header>
						<span class="operator-section-label">当前规则</span>
						<small>{active.rules.length}</small>
					</header>
					<div class="rule-cloud">
						{#each active.rules.slice(0, 12) as rule (rule.id)}
							<span class="operator-chip">{rule.kind}: {rule.value}</span>
						{/each}
					</div>
				</section>
			{/if}

			{#if active?.candidates.length}
				<section class="result-section">
					<header>
						<span class="operator-section-label">候选预览</span>
						<button class="text-action" type="button" onclick={toggleAllCandidates}>
							{selectedIds.length === active.candidates.length ? '清空' : '全选'}
						</button>
					</header>
					<div class="candidate-list">
						{#each active.candidates.slice(0, 8) as candidate (candidate.id)}
							<article
								class="candidate-item"
								class:is-selected={selectedIds.includes(candidate.id)}
							>
								<button
									class="candidate-check"
									type="button"
									title="选择候选"
									onclick={() => toggleCandidate(candidate)}
								>
									{#if selectedIds.includes(candidate.id)}
										<CheckIcon />
									{:else}
										<SquareIcon />
									{/if}
								</button>
								<div class="candidate-item__body">
									<a href={candidate.sourceUrl} target="_blank" rel="noreferrer">
										{candidate.title}
									</a>
									<p>{candidate.reason}</p>
									<div class="candidate-score">
										<span style:width="{candidate.score * 100}%"></span>
									</div>
									<div class="frame-strip">
										{#each candidate.evidence.frames?.slice(0, 3) ?? [] as frame (frame.url ?? frame.label ?? 'frame')}
											{#if frame.url}
												<figure>
													<img
														src={frame.url}
														alt={`${candidate.title} ${frame.label ?? '帧证据'}`}
													/>
													<figcaption>{frame.label}</figcaption>
												</figure>
											{/if}
										{/each}
									</div>
									<footer>
										<code>{candidate.bvid}</code>
										<code>{candidate.action}</code>
										<span>{candidate.upperName}</span>
									</footer>
								</div>
							</article>
						{/each}
					</div>
					<button class="text-action" type="button" onclick={() => saveCandidateSelection(true)}>
						保存候选选择
					</button>
				</section>
			{/if}

			{#if pendingApproval}
				<section class="approval-strip">
					<Clock3Icon />
					<div>
						<strong>等待人工确认</strong>
						<p>{pendingApproval.summary}</p>
					</div>
				</section>
			{/if}

			{#if active?.artifacts.length}
				<section class="result-section">
					<header>
						<span class="operator-section-label">结果产物</span>
						<small>{active.artifacts.length}</small>
					</header>
					<div class="artifact-list">
						{#each active.artifacts.slice(0, 5) as artifact (artifact.id)}
							<details>
								<summary>
									<span>{artifact.title}</span>
									<code>{artifact.kind}</code>
								</summary>
								{#if artifactTools(artifact).length}
									<div class="artifact-tools">
										{#each artifactTools(artifact) as tool (String(tool.tool ?? 'tool'))}
											<div>
												<strong>{String(tool.tool ?? 'tool')}</strong>
												<span>
													{String(
														(tool as { coverage?: { rowCount?: number } }).coverage?.rowCount ?? 0
													)}
													行
												</span>
											</div>
										{/each}
									</div>
								{:else}
									<pre>{JSON.stringify(artifact.content, null, 2)}</pre>
								{/if}
							</details>
						{/each}
					</div>
				</section>
			{/if}
		</aside>
	</div>

	<Sheet.Root bind:open={historySheetOpen}>
		<Sheet.Content side="left" class="operator-sheet operator-sheet--history">
			<Sheet.Header>
				<Sheet.Title>任务与长对话</Sheet.Title>
				<Sheet.Description>切换当前快捷操作上下文</Sheet.Description>
			</Sheet.Header>
			<div class="operator-sheet__scroll">
				<button
					class="primary-action operator-sheet__new"
					type="button"
					onclick={createConversation}
				>
					<MessageSquarePlusIcon />
					新建对话
				</button>
				<span class="operator-section-label">任务</span>
				<div class="task-stack operator-sheet__stack">
					{#each activeTasks.slice(0, 20) as task (task.id)}
						<button
							type="button"
							class="task-row"
							class:is-active={task.id === active?.task?.id}
							onclick={() => {
								historySheetOpen = false;
								if (task.conversationId) void openConversation(task.conversationId);
							}}
						>
							<span class="task-row__status task-row__status--{task.status}"></span>
							<span class="task-row__body">
								<strong>{task.title}</strong>
								<small>{taskStatusLabel(task.status)} · {task.mode}</small>
							</span>
							<ChevronRightIcon />
						</button>
					{:else}
						<div class="operator-empty">暂无任务</div>
					{/each}
				</div>
				<span class="operator-section-label">长对话</span>
				<div class="conversation-stack operator-sheet__stack">
					{#each visibleConversations as conversation (conversation.id)}
						<button
							type="button"
							class="conversation-row"
							class:is-active={conversation.id === active?.conversation.id}
							onclick={() => {
								historySheetOpen = false;
								void openConversation(conversation.id);
							}}
						>
							<span>{conversation.title}</span>
							<small>{formatTime(conversation.updatedAt)}</small>
						</button>
					{/each}
				</div>
			</div>
		</Sheet.Content>
	</Sheet.Root>

	<Sheet.Root bind:open={resultsSheetOpen}>
		<Sheet.Content side="right" class="operator-sheet operator-sheet--results">
			<Sheet.Header>
				<Sheet.Title>运行结果</Sheet.Title>
				<Sheet.Description>
					{active?.task ? taskStatusLabel(active.task.status) : '等待任务'}
				</Sheet.Description>
			</Sheet.Header>
			<div class="operator-sheet__scroll operator-sheet__results">
				{#if active?.task}
					<div class="task-summary">
						<div>
							<span>模式</span>
							<strong>{active.task.mode}</strong>
						</div>
						<div>
							<span>动作</span>
							<strong>{String(active.plan?.favoriteAction ?? 'none')}</strong>
						</div>
						<div>
							<span>目标</span>
							<strong>{active.task.folderName ?? active.task.folderId ?? '—'}</strong>
						</div>
						<div>
							<span>候选</span>
							<strong>{active.candidates.length}</strong>
						</div>
					</div>

					{#if latestRun}
						<div class="run-meter">
							<div class="run-meter__head">
								<span>{latestRun.phase}</span>
								<strong>{latestRun.current}/{latestRun.total || '—'}</strong>
							</div>
							<div class="run-meter__track">
								<span
									style:width="{(latestRun.total ? latestRun.current / latestRun.total : 0.04) *
										100}%"
								></span>
							</div>
							<p>{latestRun.message}</p>
						</div>
					{/if}

					<div class="result-actions">
						{#if ['ready', 'completed', 'failed', 'waiting_for_user'].includes(active.task.status)}
							<button
								type="button"
								class="primary-action"
								disabled={actionBusy}
								onclick={runPreview}
							>
								<PlayIcon />
								运行预览
							</button>
						{/if}
						{#if pendingApproval}
							<button
								type="button"
								class="primary-action"
								disabled={actionBusy}
								onclick={() => decideApproval(true)}
							>
								<CheckIcon />
								批准候选
							</button>
							<button
								type="button"
								class="secondary-action"
								disabled={actionBusy}
								onclick={() => decideApproval(false)}
							>
								<XIcon />
								拒绝
							</button>
						{/if}
						{#if active.task.status === 'approved'}
							<button
								type="button"
								class="danger-action"
								disabled={actionBusy}
								onclick={executeTask}
							>
								<ShieldCheckIcon />
								执行 {selectedIds.length} 条
							</button>
						{/if}
					</div>

					{#if pendingApproval}
						<div class="approval-strip">
							<Clock3Icon />
							<div>
								<strong>等待人工确认</strong>
								<p>{pendingApproval.summary}</p>
							</div>
						</div>
					{/if}

					{#if active.rules.length}
						<section class="result-section">
							<header>
								<span class="operator-section-label">当前规则</span>
								<small>{active.rules.length}</small>
							</header>
							<div class="rule-cloud">
								{#each active.rules as rule (rule.id)}
									<span class="operator-chip">{rule.kind}: {rule.value}</span>
								{/each}
							</div>
						</section>
					{/if}

					{#if active.candidates.length}
						<section class="result-section">
							<header>
								<span class="operator-section-label">候选预览</span>
								<small>{selectedIds.length} 已选</small>
							</header>
							<div class="candidate-list operator-sheet__candidate-list">
								{#each active.candidates as candidate (candidate.id)}
									<article
										class="candidate-item"
										class:is-selected={selectedIds.includes(candidate.id)}
									>
										<button
											class="candidate-check"
											type="button"
											title="选择候选"
											onclick={() => toggleCandidate(candidate)}
										>
											{#if selectedIds.includes(candidate.id)}
												<CheckIcon />
											{:else}
												<SquareIcon />
											{/if}
										</button>
										<div class="candidate-item__body">
											<a href={candidate.sourceUrl} target="_blank" rel="noreferrer">
												{candidate.title}
											</a>
											<p>{candidate.reason}</p>
											<div class="frame-strip">
												{#each candidate.evidence.frames?.slice(0, 3) ?? [] as frame (frame.url ?? frame.label ?? 'frame')}
													{#if frame.url}
														<figure>
															<img
																src={frame.url}
																alt={`${candidate.title} ${frame.label ?? '帧证据'}`}
															/>
															<figcaption>{frame.label}</figcaption>
														</figure>
													{/if}
												{/each}
											</div>
										</div>
									</article>
								{/each}
							</div>
							<button
								class="text-action"
								type="button"
								onclick={() => saveCandidateSelection(true)}
							>
								保存候选选择
							</button>
						</section>
					{/if}

					{#if active.artifacts.length}
						<section class="result-section">
							<header>
								<span class="operator-section-label">结果产物</span>
								<small>{active.artifacts.length}</small>
							</header>
							<div class="artifact-list">
								{#each active.artifacts.slice(0, 8) as artifact (artifact.id)}
									<details>
										<summary>
											<span>{artifact.title}</span>
											<code>{artifact.kind}</code>
										</summary>
										<pre>{JSON.stringify(artifact.content, null, 2)}</pre>
									</details>
								{/each}
							</div>
						</section>
					{/if}
				{:else}
					<div class="operator-empty">暂无运行结果</div>
				{/if}
			</div>
		</Sheet.Content>
	</Sheet.Root>
</div>

<style>
	.operator-workbench {
		display: flex;
		flex-direction: column;
		gap: var(--space-sm);
		height: calc(100dvh - 1rem - 64px - var(--space-md) - var(--space-md));
		max-width: var(--container);
		min-height: 0;
		margin-inline: auto;
		overflow: hidden;
	}

	.operator-head {
		display: flex;
		flex: 0 0 46px;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-md);
		min-width: 0;
		padding-bottom: var(--space-xs);
		border-bottom: 1px solid var(--color-ink);
	}

	.operator-head__title {
		display: flex;
		align-items: center;
		gap: 9px;
		min-width: 0;
	}

	.operator-head__title :global(svg) {
		width: 17px;
		height: 17px;
		color: var(--color-accent);
	}

	.operator-head h1 {
		margin: 0;
		font-family: var(--font-display);
		font-size: var(--text-xl);
		line-height: 1;
		letter-spacing: 0;
	}

	.operator-head__status {
		display: flex;
		align-items: center;
		gap: 8px;
	}

	.operator-head__status {
		flex-wrap: wrap;
		justify-content: flex-end;
		color: var(--color-muted);
		font-size: var(--text-xs);
	}

	.operator-head__status code {
		padding: 3px 7px;
		border: 1px solid var(--color-rule-2);
		border-radius: var(--radius-control);
		background: var(--color-paper-2);
		color: var(--color-ink-2);
	}

	.status-dot {
		width: 7px;
		height: 7px;
		border-radius: 50%;
	}

	.status-dot--ready {
		background: var(--status-complete);
		box-shadow: 0 0 0 3px var(--status-complete-soft);
	}

	.status-dot--offline {
		background: var(--status-failed);
		box-shadow: 0 0 0 3px var(--status-failed-soft);
	}

	.operator-unavailable {
		display: flex;
		gap: var(--space-sm);
		padding: var(--space-md);
		border: 1px solid var(--status-failed);
		border-radius: var(--radius-card);
		background: color-mix(in oklab, var(--status-failed-soft) 68%, var(--color-plate));
		color: var(--status-failed-ink);
	}

	.operator-unavailable :global(svg) {
		width: 20px;
		height: 20px;
		flex: none;
	}

	.operator-unavailable p {
		max-width: 100ch;
		margin: 4px 0 0;
		font-size: var(--text-sm);
		line-height: 1.6;
	}

	.operator-grid {
		display: grid;
		grid-template-columns: minmax(210px, 250px) minmax(0, 1fr) minmax(300px, 370px);
		grid-template-rows: minmax(0, 1fr);
		flex: 1;
		min-height: 0;
		border: 1px solid var(--color-rule);
		border-radius: var(--radius-card);
		background: var(--color-plate);
		overflow: hidden;
	}

	.operator-rail,
	.operator-dialogue {
		min-width: 0;
		min-height: 0;
	}

	.operator-rail {
		display: flex;
		flex-direction: column;
		height: 100%;
		min-height: 0;
		overflow: hidden;
		background: var(--color-paper-2);
	}

	.operator-rail--history {
		border-right: 1px solid var(--color-rule);
	}

	.operator-rail--results {
		gap: var(--space-sm);
		padding: var(--space-md);
		overflow-y: auto;
		overscroll-behavior: contain;
		border-left: 1px solid var(--color-rule);
	}

	.operator-rail__head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 10px;
		min-height: 52px;
		padding: 10px 12px;
		border-bottom: 1px solid var(--color-rule-2);
	}

	.operator-rail__head > div {
		display: flex;
		align-items: baseline;
		gap: 8px;
		min-width: 0;
	}

	.operator-rail__head strong {
		font-family: var(--font-display);
		font-size: var(--text-lg);
		font-variant-numeric: tabular-nums;
	}

	.operator-rail__head > :global(svg) {
		width: 17px;
		height: 17px;
		color: var(--color-muted);
	}

	.operator-section-label {
		color: var(--color-muted);
		font-size: 0.67rem;
		font-weight: 700;
		letter-spacing: 0.08em;
		text-transform: uppercase;
	}

	.icon-action {
		display: grid;
		width: 30px;
		height: 30px;
		flex: none;
		place-items: center;
		border-radius: var(--radius-control);
		color: var(--color-muted);
	}

	.icon-action:hover {
		background: var(--color-paper-3);
		color: var(--color-ink);
	}

	.icon-action:disabled {
		opacity: 0.4;
	}

	.icon-action :global(svg) {
		width: 15px;
		height: 15px;
	}

	.operator-search {
		position: relative;
		margin: 10px 12px 4px;
	}

	.operator-search :global(svg) {
		position: absolute;
		top: 9px;
		left: 10px;
		width: 14px;
		height: 14px;
		color: var(--color-muted);
		pointer-events: none;
	}

	.operator-search input,
	.composer-context input,
	.composer-context select {
		width: 100%;
		height: 32px;
		border: 1px solid var(--color-rule);
		border-radius: var(--radius-control);
		background: var(--color-plate);
		color: var(--color-ink);
		font: 400 var(--text-xs) var(--font-body);
		outline: none;
	}

	.operator-search input {
		padding: 0 10px 0 30px;
	}

	.operator-search input:focus,
	.composer-context input:focus,
	.composer-context select:focus,
	.operator-composer textarea:focus {
		border-color: var(--color-focus);
		box-shadow: 0 0 0 2px color-mix(in oklab, var(--color-focus) 22%, transparent);
	}

	.operator-history-body {
		display: grid;
		grid-template-rows: minmax(0, 1.15fr) auto minmax(0, 0.85fr);
		flex: 1;
		min-height: 0;
		overflow: hidden;
	}

	.task-stack,
	.conversation-stack {
		display: flex;
		flex-direction: column;
		gap: 2px;
		min-height: 0;
		padding: 6px 8px;
		overflow-y: auto;
		overscroll-behavior: contain;
	}

	.task-row,
	.conversation-row {
		width: 100%;
		text-align: left;
		border-radius: var(--radius-control);
	}

	.task-row {
		display: grid;
		grid-template-columns: 7px minmax(0, 1fr) 14px;
		align-items: center;
		gap: 9px;
		min-height: 48px;
		padding: 7px 8px;
	}

	.task-row:hover,
	.conversation-row:hover,
	.task-row.is-active,
	.conversation-row.is-active {
		background: var(--color-plate);
	}

	.task-row__status {
		width: 7px;
		height: 7px;
		border-radius: 50%;
		background: var(--status-neutral);
	}

	.task-row__status--ready,
	.task-row__status--completed {
		background: var(--status-complete);
	}

	.task-row__status--waiting_for_approval,
	.task-row__status--waiting_for_user,
	.task-row__status--approved {
		background: var(--status-waiting);
	}

	.task-row__status--failed {
		background: var(--status-failed);
	}

	.task-row__body,
	.conversation-row {
		display: grid;
		gap: 3px;
		min-width: 0;
	}

	.task-row__body strong,
	.conversation-row span {
		overflow: hidden;
		font-size: var(--text-xs);
		font-weight: 600;
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	.task-row__body small,
	.conversation-row small {
		color: var(--color-muted);
		font-size: 0.68rem;
	}

	.task-row :global(svg) {
		width: 13px;
		height: 13px;
		color: var(--color-muted);
	}

	.operator-rail__subhead {
		display: flex;
		flex: 0 0 auto;
		align-items: center;
		justify-content: space-between;
		margin-top: 0;
		padding: 10px 12px 4px;
		border-top: 1px solid var(--color-rule-2);
		border-bottom: 1px solid var(--color-rule-2);
	}

	.operator-rail__subhead :global(svg) {
		width: 14px;
		height: 14px;
		color: var(--color-muted);
	}

	.conversation-stack {
		max-height: none;
	}

	.conversation-row {
		padding: 8px;
	}

	.operator-dialogue {
		display: grid;
		grid-template-rows: auto minmax(0, 1fr) auto;
		height: 100%;
		min-height: 0;
		overflow: hidden;
		background: var(--color-plate);
	}

	.operator-dialogue__head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 12px;
		min-height: 56px;
		padding: 11px 16px;
		border-bottom: 1px solid var(--color-rule-2);
	}

	.operator-dialogue__actions {
		display: flex;
		align-items: center;
		gap: 6px;
		flex-shrink: 0;
	}

	.operator-mobile-action {
		display: none;
	}

	.operator-dialogue__head h2 {
		margin: 3px 0 0;
		overflow: hidden;
		font-family: var(--font-display);
		font-size: var(--text-lg);
		letter-spacing: 0;
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	.chat-stream {
		display: flex;
		flex-direction: column;
		gap: 14px;
		min-height: 0;
		max-height: none;
		padding: 20px;
		overflow-y: auto;
		overscroll-behavior: contain;
		scrollbar-width: thin;
	}

	.chat-message {
		display: grid;
		gap: 5px;
		max-width: 86%;
		padding: 11px 13px;
		border: 1px solid var(--color-rule-2);
		border-radius: var(--radius-card);
		background: var(--color-paper-2);
	}

	.chat-message--user {
		align-self: flex-end;
		border-color: var(--color-primary-action);
		background: var(--color-primary-action);
		color: var(--color-primary-action-ink);
	}

	.chat-message--assistant {
		align-self: flex-start;
		border-left: 3px solid var(--color-accent);
		background: var(--color-paper);
	}

	.chat-message__role {
		color: var(--color-muted);
		font-size: 0.66rem;
		font-weight: 700;
		letter-spacing: 0.06em;
		text-transform: uppercase;
	}

	.chat-message--user .chat-message__role,
	.chat-message--user time {
		color: color-mix(in oklab, var(--color-primary-action-ink) 68%, transparent);
	}

	.chat-message p {
		margin: 0;
		font-size: var(--text-sm);
		line-height: 1.65;
		white-space: pre-wrap;
	}

	.chat-message time {
		color: var(--color-muted);
		font-size: 0.66rem;
	}

	.operator-composer {
		border-top: 1px solid var(--color-rule);
		background: var(--color-paper-2);
		padding: 10px 12px 12px;
	}

	.composer-context {
		display: grid;
		grid-template-columns: minmax(140px, 1fr) minmax(130px, 0.8fr) 30px;
		gap: 7px;
		margin-bottom: 8px;
	}

	.composer-context label {
		position: relative;
		display: block;
	}

	.composer-context label :global(svg) {
		position: absolute;
		top: 8px;
		left: 9px;
		width: 14px;
		height: 14px;
		color: var(--color-muted);
		pointer-events: none;
	}

	.composer-context select {
		appearance: none;
		padding: 0 26px 0 29px;
	}

	.composer-new-folder {
		position: relative;
	}

	.composer-new-folder input {
		padding: 0 32px 0 9px;
	}

	.composer-new-folder button {
		position: absolute;
		top: 3px;
		right: 3px;
		display: grid;
		width: 26px;
		height: 26px;
		place-items: center;
		border-radius: var(--radius-control);
	}

	.composer-new-folder button:hover {
		background: var(--color-paper-3);
	}

	.composer-new-folder button :global(svg) {
		width: 14px;
		height: 14px;
	}

	.operator-composer textarea {
		width: 100%;
		min-height: 78px;
		resize: vertical;
		border: 1px solid var(--color-rule);
		border-radius: var(--radius-control);
		background: var(--color-plate);
		padding: 10px 12px;
		color: var(--color-ink);
		font: 400 var(--text-sm)/1.6 var(--font-body);
		outline: none;
	}

	.operator-composer__actions {
		display: flex;
		align-items: center;
		justify-content: space-between;
		margin-top: 8px;
		color: var(--color-muted);
		font-size: 0.68rem;
	}

	.send-button,
	.primary-action,
	.secondary-action,
	.danger-action {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		gap: 7px;
		min-height: 34px;
		border: 1px solid transparent;
		border-radius: var(--radius-control);
		padding: 0 12px;
		font-size: var(--text-xs);
		font-weight: 650;
	}

	.send-button,
	.primary-action {
		background: var(--color-primary-action);
		color: var(--color-primary-action-ink);
	}

	.secondary-action {
		border-color: var(--color-rule);
		background: var(--color-plate);
		color: var(--color-ink);
	}

	.danger-action {
		border-color: var(--status-failed);
		background: var(--status-failed-soft);
		color: var(--status-failed-ink);
	}

	.send-button:disabled,
	.primary-action:disabled,
	.secondary-action:disabled,
	.danger-action:disabled {
		opacity: 0.42;
	}

	.send-button :global(svg),
	.primary-action :global(svg),
	.secondary-action :global(svg),
	.danger-action :global(svg) {
		width: 14px;
		height: 14px;
	}

	.text-action {
		color: var(--color-accent);
		font-size: var(--text-xs);
		font-weight: 650;
	}

	.task-summary {
		display: grid;
		grid-template-columns: 1fr 1fr;
		gap: 1px;
		border: 1px solid var(--color-rule-2);
		border-radius: var(--radius-control);
		background: var(--color-rule-2);
		overflow: hidden;
	}

	.task-summary div {
		display: grid;
		gap: 3px;
		padding: 9px;
		background: var(--color-plate);
	}

	.task-summary span {
		color: var(--color-muted);
		font-size: 0.66rem;
	}

	.task-summary strong {
		overflow: hidden;
		font-size: var(--text-xs);
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	.run-meter {
		display: grid;
		gap: 6px;
		padding: 2px 0 4px;
	}

	.run-meter__head {
		display: flex;
		justify-content: space-between;
		font-size: var(--text-xs);
	}

	.run-meter__head span {
		color: var(--color-muted);
	}

	.run-meter__track,
	.candidate-score {
		height: 4px;
		border-radius: var(--radius-pill);
		background: var(--color-paper-3);
		overflow: hidden;
	}

	.run-meter__track span,
	.candidate-score span {
		display: block;
		height: 100%;
		border-radius: inherit;
		background: var(--color-accent);
	}

	.run-meter p {
		margin: 0;
		color: var(--color-muted);
		font-size: 0.7rem;
		line-height: 1.5;
	}

	.result-actions {
		display: flex;
		flex-wrap: wrap;
		gap: 7px;
	}

	.result-section {
		display: grid;
		gap: 8px;
		padding-top: 10px;
		border-top: 1px solid var(--color-rule-2);
	}

	.result-section header {
		display: flex;
		align-items: center;
		justify-content: space-between;
	}

	.result-section header small {
		color: var(--color-muted);
		font-size: 0.68rem;
	}

	.rule-cloud {
		display: flex;
		flex-wrap: wrap;
		gap: 5px;
	}

	.operator-chip {
		display: inline-flex;
		align-items: center;
		min-height: 23px;
		padding: 3px 7px;
		border: 1px solid var(--color-rule-2);
		border-radius: var(--radius-pill);
		background: var(--color-paper-2);
		color: var(--color-ink-2);
		font-size: 0.66rem;
	}

	.operator-chip--danger {
		border-color: var(--status-failed);
		background: var(--status-failed-soft);
		color: var(--status-failed-ink);
	}

	.candidate-list {
		display: grid;
		gap: 8px;
		max-height: 430px;
		overflow-y: auto;
		scrollbar-width: thin;
	}

	.candidate-item {
		display: grid;
		grid-template-columns: 24px minmax(0, 1fr);
		gap: 7px;
		padding: 8px;
		border: 1px solid var(--color-rule-2);
		border-radius: var(--radius-card);
		background: var(--color-paper);
	}

	.candidate-item.is-selected {
		border-color: var(--color-accent);
	}

	.candidate-check {
		display: grid;
		width: 22px;
		height: 22px;
		place-items: center;
		border-radius: var(--radius-control);
		color: var(--color-muted);
	}

	.candidate-check :global(svg) {
		width: 15px;
		height: 15px;
	}

	.candidate-item__body {
		display: grid;
		gap: 5px;
		min-width: 0;
	}

	.candidate-item__body a {
		overflow: hidden;
		font-size: var(--text-xs);
		font-weight: 650;
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	.candidate-item__body a:hover {
		color: var(--color-accent);
	}

	.candidate-item__body p {
		margin: 0;
		color: var(--color-muted);
		font-size: 0.68rem;
		line-height: 1.45;
	}

	.frame-strip {
		display: grid;
		grid-template-columns: repeat(3, minmax(0, 1fr));
		gap: 4px;
	}

	.frame-strip figure {
		position: relative;
		aspect-ratio: 16 / 9;
		margin: 0;
		border-radius: 3px;
		background: var(--color-paper-3);
		overflow: hidden;
	}

	.frame-strip img {
		width: 100%;
		height: 100%;
		object-fit: cover;
	}

	.frame-strip figcaption {
		position: absolute;
		left: 3px;
		bottom: 3px;
		padding: 1px 4px;
		border-radius: 2px;
		background: color-mix(in oklab, var(--color-ink) 76%, transparent);
		color: var(--color-paper);
		font-size: 0.56rem;
	}

	.candidate-item footer {
		display: flex;
		align-items: center;
		gap: 5px;
		min-width: 0;
		color: var(--color-muted);
		font-size: 0.62rem;
	}

	.candidate-item footer code {
		padding: 1px 4px;
		border-radius: 2px;
		background: var(--color-paper-2);
	}

	.candidate-item footer span {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	.approval-strip {
		display: flex;
		gap: 8px;
		padding: 10px;
		border: 1px solid var(--status-waiting);
		border-radius: var(--radius-card);
		background: var(--status-waiting-soft);
		color: var(--status-waiting-ink);
	}

	.approval-strip :global(svg) {
		width: 17px;
		height: 17px;
		flex: none;
	}

	.approval-strip p {
		margin: 3px 0 0;
		font-size: 0.7rem;
		line-height: 1.5;
	}

	.artifact-list {
		display: grid;
		gap: 5px;
	}

	.artifact-list details {
		border: 1px solid var(--color-rule-2);
		border-radius: var(--radius-control);
		background: var(--color-paper);
	}

	.artifact-list summary {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 8px;
		padding: 7px 8px;
		cursor: pointer;
		font-size: var(--text-xs);
	}

	.artifact-list summary code {
		color: var(--color-muted);
		font-size: 0.62rem;
	}

	.artifact-list pre {
		max-height: 220px;
		margin: 0;
		padding: 8px;
		overflow: auto;
		border-top: 1px solid var(--color-rule-2);
		font-size: 0.66rem;
		white-space: pre-wrap;
	}

	.artifact-tools {
		display: grid;
		border-top: 1px solid var(--color-rule-2);
	}

	.artifact-tools div {
		display: flex;
		justify-content: space-between;
		padding: 6px 8px;
		font-size: 0.68rem;
	}

	.artifact-tools div + div {
		border-top: 1px solid var(--color-rule-2);
	}

	.operator-empty {
		padding: 16px 10px;
		color: var(--color-muted);
		font-size: var(--text-xs);
		text-align: center;
	}

	.operator-empty--center {
		display: grid;
		place-items: center;
		align-content: center;
		min-height: 260px;
		gap: 8px;
	}

	.operator-empty--center :global(svg) {
		width: 26px;
		height: 26px;
		color: var(--color-accent);
	}

	.operator-empty--center p {
		margin: 0;
	}

	.operator-loading {
		display: flex;
		align-items: center;
		justify-content: center;
		gap: 8px;
		min-height: 320px;
		color: var(--color-muted);
		font-size: var(--text-sm);
	}

	.spin {
		animation: spin 0.8s linear infinite;
	}

	:global(.operator-sheet) {
		gap: 0;
		padding: 0;
		background: var(--color-paper);
	}

	:global(.operator-sheet--history) {
		width: min(86vw, 360px) !important;
	}

	:global(.operator-sheet--results) {
		width: min(94vw, 440px) !important;
	}

	:global(.operator-sheet) :global([data-slot='sheet-header']) {
		flex: 0 0 auto;
		padding: 18px 18px 13px;
		border-bottom: 1px solid var(--color-rule-2);
	}

	:global(.operator-sheet) :global([data-slot='sheet-title']) {
		font-family: var(--font-display);
		font-size: var(--text-xl);
	}

	.operator-sheet__scroll {
		display: grid;
		align-content: start;
		gap: var(--space-sm);
		min-height: 0;
		padding: 14px 18px 24px;
		overflow-y: auto;
		overscroll-behavior: contain;
	}

	.operator-sheet__new {
		justify-self: start;
	}

	.operator-sheet__stack {
		max-height: none;
		border: 1px solid var(--color-rule-2);
		border-radius: var(--radius-control);
		background: var(--color-paper-2);
	}

	.operator-sheet__results {
		display: flex;
		flex-direction: column;
		gap: var(--space-sm);
	}

	.operator-sheet__candidate-list {
		max-height: none;
		overflow: visible;
	}

	@keyframes spin {
		to {
			transform: rotate(360deg);
		}
	}

	:global(:root[data-ui-theme='terrazzo']) .operator-grid {
		border-width: 2px;
		border-color: var(--color-ink);
		box-shadow: 6px 6px 0 var(--color-paper-3);
	}

	:global(:root[data-ui-theme='vantage']) .operator-chip,
	:global(:root[data-ui-theme='vantage']) .candidate-item,
	:global(:root[data-ui-theme='vantage']) .task-summary {
		border-radius: var(--radius-pill);
	}

	:global(:root[data-ui-theme='folio']) .operator-dialogue {
		background: var(--color-paper);
	}

	@media (max-width: 78rem) {
		.operator-grid {
			grid-template-columns: minmax(190px, 220px) minmax(0, 1fr) minmax(280px, 320px);
		}
	}

	@media (max-width: 64rem) {
		.operator-grid {
			grid-template-columns: 180px minmax(0, 1fr) 280px;
		}
	}

	@media (max-width: 60rem) {
		.operator-workbench {
			height: calc(100dvh - 1rem - 56px - var(--space-sm) - var(--space-md));
		}
	}

	@media (max-width: 52rem) {
		.operator-workbench {
			height: calc(100dvh - 1rem - 56px - var(--space-sm) - var(--space-md));
		}

		.operator-head {
			flex-basis: 42px;
			gap: var(--space-xs);
			align-items: center;
			padding-bottom: 4px;
		}

		.operator-head__status {
			flex-wrap: nowrap;
			justify-content: flex-end;
			overflow: hidden;
			font-size: 0.68rem;
			white-space: nowrap;
		}

		.operator-head__status code {
			overflow: hidden;
			max-width: 120px;
			text-overflow: ellipsis;
		}

		.operator-grid {
			display: grid;
			grid-template-columns: minmax(0, 1fr);
			grid-template-rows: minmax(0, 1fr);
			min-height: 0;
			overflow: hidden;
			border-radius: var(--radius-card);
		}

		.operator-rail--history,
		.operator-rail--results {
			display: none;
		}

		.operator-mobile-action {
			display: grid;
		}

		.operator-dialogue__head {
			min-height: 50px;
			padding: 8px 10px;
		}

		.chat-stream {
			min-height: 0;
			max-height: none;
			padding: 14px;
		}

		.chat-message {
			max-width: 96%;
		}

		.composer-context {
			grid-template-columns: minmax(0, 1fr) 32px;
		}

		.composer-new-folder {
			display: none;
		}

		.operator-composer {
			padding-bottom: 62px;
		}
	}
</style>
