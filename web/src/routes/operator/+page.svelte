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
		OperatorDiscoverResponse,
		OperatorEtaLoginResponse,
		OperatorModelCatalog,
		OperatorModelPreset,
		OperatorModelSource,
		OperatorRun
	} from '$lib/types';
	import { toast } from 'svelte-sonner';
	import BotIcon from '@lucide/svelte/icons/bot';
	import ArrowLeftIcon from '@lucide/svelte/icons/arrow-left';
	import ArrowRightIcon from '@lucide/svelte/icons/arrow-right';
	import BrainIcon from '@lucide/svelte/icons/brain';
	import CloudIcon from '@lucide/svelte/icons/cloud';
	import CodeIcon from '@lucide/svelte/icons/code';
	import GemIcon from '@lucide/svelte/icons/gem';
	import GlobeIcon from '@lucide/svelte/icons/globe';
	import KeyRoundIcon from '@lucide/svelte/icons/key-round';
	import MoonIcon from '@lucide/svelte/icons/moon';
	import RouteIcon from '@lucide/svelte/icons/route';
	import ServerCogIcon from '@lucide/svelte/icons/server-cog';
	import SparkleIcon from '@lucide/svelte/icons/sparkle';
	import TerminalIcon from '@lucide/svelte/icons/terminal';
	import Trash2Icon from '@lucide/svelte/icons/trash-2';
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
	let modelServicesOpen = $state(false);
	let modelCatalog = $state<OperatorModelCatalog | null>(null);
	let modelSheetView = $state<'list' | 'detail' | 'wizard'>('list');
	let selectedModelSourceId = $state<number | null>(null);
	let modelServicesBusy = $state(false);
	let modelServicesError = $state('');
	let selectedModelKey = $state('');
	let wizardStep = $state(1);
	let wizardPreset = $state<OperatorModelPreset | null>(null);
	let wizardBaseUrl = $state('');
	let wizardApiKey = $state('');
	let wizardManualModels = $state('');
	let wizardModels = $state<string[]>([]);
	let wizardDefaultModel = $state('');
	let wizardDiscovery = $state<OperatorDiscoverResponse | null>(null);
	let wizardSourceId = $state<number | null>(null);
	let wizardBusy = $state(false);
	let wizardError = $state('');
	let detailNewKey = $state('');
	let modelConfirmAction = $state<'disable' | 'delete' | null>(null);
	let etaLogin = $state<OperatorEtaLoginResponse | null>(null);
	let etaLoginConnector = $state('');
	let etaLoginApiKey = $state('');
	let etaConnectionConfirm = $state<string | null>(null);
	let etaConnectionBusy = $state<string | null>(null);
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
	const selectedModelSource = $derived(
		modelCatalog?.sources.find((source) => source.id === selectedModelSourceId) ?? null
	);
	const availableModels = $derived(
		(modelCatalog?.sources ?? [])
			.filter((source) => source.enabled)
			.flatMap((source) =>
				source.models
					.filter((model) => model.enabled)
					.map((model) => ({
						key: `${source.id}:${model.modelId}`,
						sourceId: source.id,
						sourceName: source.name,
						modelId: model.modelId,
						modelName: model.displayName
					}))
			)
	);
	const wizardGroups = $derived([
		{
			key: 'recommended',
			label: '推荐',
			presets: (modelCatalog?.presets ?? []).filter((preset) => preset.group === 'recommended')
		},
		{
			key: 'subscription',
			label: '订阅登录',
			presets: (modelCatalog?.presets ?? []).filter((preset) => preset.group === 'subscription')
		},
		{
			key: 'api_key',
			label: 'API Key',
			presets: (modelCatalog?.presets ?? []).filter((preset) => preset.group === 'api_key')
		},
		{
			key: 'custom',
			label: '自定义',
			presets: (modelCatalog?.presets ?? []).filter((preset) => preset.group === 'custom')
		}
	]);
	onMount(() => {
		setBreadcrumb([{ label: '快捷操作' }]);
		void initialize();
	});

	async function initialize() {
		loading = true;
		try {
			bootstrap = (await api.getOperatorBootstrap()).data;
			await loadModelCatalog();
			await loadFolders();
			const requested = Number(page.url.searchParams.get('conversation'));
			if (requested) {
				await openConversation(requested);
			} else if (bootstrap.conversations[0]) {
				await openConversation(bootstrap.conversations[0].id);
			}
			const usableModels = availableModels.length;
			if (usableModels === 0) {
				modelServicesOpen = true;
				modelSheetView = 'list';
			}
		} catch (error) {
			toast.error('加载 Operator 失败', { description: errorMessage(error) });
		} finally {
			loading = false;
		}
	}

	async function loadModelCatalog() {
		modelCatalog = (await api.getOperatorModelCatalog()).data;
		if (selectedModelSourceId !== null) {
			const source = modelCatalog.sources.find((item) => item.id === selectedModelSourceId);
			if (!source) {
				selectedModelSourceId = null;
				modelSheetView = 'list';
			}
		}
		if (!selectedModelKey) {
			const current = modelCatalog.defaultModel;
			if (current) selectedModelKey = `${current.sourceId}:${current.modelId}`;
		}
	}

	function openModelServices(view: 'list' | 'detail' | 'wizard' = 'list') {
		modelServicesError = '';
		modelSheetView = view;
		modelServicesOpen = true;
		void loadModelCatalog().catch((error) => {
			modelServicesError = errorMessage(error);
		});
	}

	function openModelSource(sourceId: number) {
		selectedModelSourceId = sourceId;
		modelSheetView = 'detail';
		modelConfirmAction = null;
		detailNewKey = '';
		modelServicesError = '';
		void loadModelCatalog().catch((error) => {
			modelServicesError = errorMessage(error);
		});
	}

	function resetModelWizard() {
		wizardStep = 1;
		wizardPreset = null;
		wizardBaseUrl = '';
		wizardApiKey = '';
		wizardManualModels = '';
		wizardModels = [];
		wizardDefaultModel = '';
		wizardDiscovery = null;
		wizardSourceId = null;
		wizardError = '';
		wizardBusy = false;
	}

	function startModelWizard() {
		resetModelWizard();
		modelSheetView = 'wizard';
		modelServicesOpen = true;
	}

	function chooseModelPreset(preset: OperatorModelPreset) {
		if (preset.authMode === 'eta_gateway') {
			const source = modelCatalog?.sources.find((item) => item.kind === 'eta_gateway');
			if (!source) {
				modelServicesError = 'Eta Token Plan 尚未由 Eta gateway 同步';
				void loadModelCatalog();
				return;
			}
			openModelSource(source.id);
			return;
		}
		wizardPreset = preset;
		wizardBaseUrl = preset.baseUrl;
		wizardDefaultModel = preset.defaultModel;
		wizardStep = 2;
		wizardError = '';
	}

	async function testWizardConnection() {
		if (!wizardPreset || wizardBusy) return;
		wizardBusy = true;
		wizardError = '';
		try {
			wizardDiscovery = (
				await api.discoverOperatorModel({
					presetKey: wizardPreset.key,
					baseUrl: wizardBaseUrl,
					apiKey: wizardApiKey || undefined,
					modelId: wizardManualModels.split(',')[0]?.trim() ?? ''
				})
			).data;
			if (wizardDiscovery.success) {
				wizardModels = wizardDiscovery.models.map((model) => model.modelId);
				wizardDefaultModel =
					wizardDefaultModel || wizardModels[0] || wizardManualModels.split(',')[0]?.trim() || '';
			} else {
				wizardError = wizardDiscovery.message;
			}
		} catch (error) {
			wizardError = errorMessage(error);
			wizardDiscovery = null;
		} finally {
			wizardBusy = false;
		}
	}

	function nextModelWizard() {
		if (wizardStep === 1) {
			if (wizardPreset) wizardStep = 2;
			return;
		}
		if (wizardStep === 2) {
			const manualModels = wizardManualModels
				.split(',')
				.map((model) => model.trim())
				.filter(Boolean);
			if (!wizardDiscovery?.success && manualModels.length === 0) {
				wizardError = '请先测试连接，或在下方手填至少一个模型 ID';
				return;
			}
			const discovered = wizardDiscovery?.models.map((model) => model.modelId) ?? [];
			wizardModels = [...new Set([...discovered, ...manualModels].filter(Boolean))];
			wizardDefaultModel = wizardDefaultModel || wizardModels[0] || '';
			wizardStep = 3;
			wizardError = '';
		}
	}

	function backModelWizard() {
		if (wizardStep > 1) {
			wizardStep -= 1;
			wizardError = '';
			return;
		}
		modelSheetView = 'list';
	}

	async function completeModelWizard() {
		if (!wizardPreset || wizardBusy || !wizardModels.length) {
			wizardError = '请至少选择一个模型';
			return;
		}
		wizardBusy = true;
		wizardError = '';
		try {
			let source: OperatorModelSource;
			if (wizardSourceId) {
				const added = await api.addOperatorModelSourceModels(wizardSourceId, {
					models: wizardModels,
					defaultModel: wizardDefaultModel
				});
				source = added.data;
			} else {
				source = (
					await api.createOperatorModelSource({
						presetKey: wizardPreset.key,
						name: wizardPreset.name,
						baseUrl: wizardBaseUrl,
						apiKey: wizardApiKey || undefined,
						models: wizardModels,
						defaultModel: wizardDefaultModel
					})
				).data;
			}
			if (wizardDefaultModel) {
				await api.setOperatorDefaultModel(source.id, wizardDefaultModel);
			}
			await loadModelCatalog();
			selectedModelSourceId = source.id;
			modelSheetView = 'detail';
			toast.success('模型服务已添加');
		} catch (error) {
			wizardError = errorMessage(error);
		} finally {
			wizardBusy = false;
		}
	}

	async function refreshEtaGateway() {
		modelServicesBusy = true;
		modelServicesError = '';
		try {
			await api.refreshOperatorEtaGateway();
			await loadModelCatalog();
			toast.success('Eta gateway 已同步');
		} catch (error) {
			modelServicesError = errorMessage(error);
		} finally {
			modelServicesBusy = false;
		}
	}

	async function startEtaLogin(connector: string) {
		etaConnectionBusy = connector;
		modelServicesError = '';
		try {
			etaLoginConnector = connector;
			etaLogin = (await api.startOperatorEtaLogin(connector)).data;
			modelServicesError = etaLogin.deviceCode || etaLogin.verificationUrl ? '' : etaLogin.message;
		} catch (error) {
			modelServicesError = errorMessage(error);
		} finally {
			etaConnectionBusy = null;
		}
	}

	async function pollEtaLogin() {
		if (!etaLogin?.id) return;
		etaConnectionBusy = etaLoginConnector || 'eta-login';
		try {
			etaLogin = (await api.pollOperatorEtaLogin(etaLogin.id)).data;
			modelServicesError = etaLogin.status === 'failed' ? etaLogin.message : modelServicesError;
			if (etaLogin.status === 'succeeded') {
				etaLogin = null;
				await loadModelCatalog();
				toast.success('Eta 账号登录成功');
			}
		} catch (error) {
			modelServicesError = errorMessage(error);
		} finally {
			etaConnectionBusy = null;
		}
	}

	async function submitEtaApiKey() {
		if (!etaLogin?.id || !etaLoginApiKey.trim()) return;
		etaConnectionBusy = etaLoginConnector || 'eta-login';
		try {
			etaLogin = (await api.submitOperatorEtaLogin(etaLogin.id, etaLoginApiKey.trim())).data;
			etaLoginApiKey = '';
			if (etaLogin.status === 'succeeded') {
				etaLogin = null;
				await loadModelCatalog();
				toast.success('Eta 凭据已提交');
			}
		} catch (error) {
			modelServicesError = errorMessage(error);
		} finally {
			etaConnectionBusy = null;
		}
	}

	async function cancelEtaLogin() {
		if (etaLogin?.id) {
			try {
				await api.cancelOperatorEtaLogin(etaLogin.id);
			} catch (error) {
				modelServicesError = errorMessage(error);
			}
		}
		etaLogin = null;
		etaLoginApiKey = '';
		etaLoginConnector = '';
	}

	async function setEtaConnectionEnabled(id: string, enabled: boolean) {
		etaConnectionBusy = id;
		try {
			await api.setOperatorEtaConnectionEnabled(id, enabled);
			await loadModelCatalog();
		} catch (error) {
			modelServicesError = errorMessage(error);
		} finally {
			etaConnectionBusy = null;
		}
	}

	async function removeEtaConnection(id: string) {
		etaConnectionBusy = id;
		try {
			await api.removeOperatorEtaConnection(id);
			etaConnectionConfirm = null;
			await loadModelCatalog();
			toast.success('Eta 账号已移除');
		} catch (error) {
			modelServicesError = errorMessage(error);
		} finally {
			etaConnectionBusy = null;
		}
	}

	async function selectConversationModel() {
		if (!active) return;
		if (!selectedModelKey) {
			await api.setOperatorConversationModel(active.conversation.id, {
				sourceId: null,
				modelId: null
			});
			const detail = await api.getOperatorConversation(active.conversation.id);
			await refreshBootstrap();
			applyDetail(detail.data);
			return;
		}
		const [sourceRaw, ...modelParts] = selectedModelKey.split(':');
		await api.setOperatorConversationModel(active.conversation.id, {
			sourceId: Number(sourceRaw),
			modelId: modelParts.join(':')
		});
		const detail = await api.getOperatorConversation(active.conversation.id);
		await refreshBootstrap();
		applyDetail(detail.data);
	}

	async function testModelSource() {
		if (!selectedModelSource) return;
		modelServicesBusy = true;
		modelServicesError = '';
		try {
			const result = (await api.testOperatorModelSource(selectedModelSource.id)).data;
			if (!result.success) modelServicesError = result.message;
			await loadModelCatalog();
			if (result.success) {
				toast.success('连接检查成功');
			} else {
				toast.error('连接检查失败');
			}
		} catch (error) {
			modelServicesError = errorMessage(error);
		} finally {
			modelServicesBusy = false;
		}
	}

	async function refreshModelSource() {
		if (!selectedModelSource) return;
		modelServicesBusy = true;
		try {
			await api.refreshOperatorModelSource(selectedModelSource.id);
			await loadModelCatalog();
			toast.success('模型目录已刷新');
		} catch (error) {
			modelServicesError = errorMessage(error);
		} finally {
			modelServicesBusy = false;
		}
	}

	async function updateModelSourceKey() {
		if (!selectedModelSource || !detailNewKey.trim()) return;
		modelServicesBusy = true;
		try {
			await api.updateOperatorModelSource(selectedModelSource.id, {
				apiKey: detailNewKey.trim()
			});
			detailNewKey = '';
			await loadModelCatalog();
			toast.success('密钥已更新');
		} catch (error) {
			modelServicesError = errorMessage(error);
		} finally {
			modelServicesBusy = false;
		}
	}

	async function setSourceEnabled(enabled: boolean) {
		if (!selectedModelSource) return;
		modelConfirmAction = null;
		modelServicesBusy = true;
		try {
			await api.setOperatorModelSourceEnabled(selectedModelSource.id, enabled);
			await loadModelCatalog();
			toast.success(enabled ? '模型服务已启用' : '模型服务已停用');
		} catch (error) {
			modelServicesError = errorMessage(error);
		} finally {
			modelServicesBusy = false;
		}
	}

	async function deleteModelSource() {
		if (!selectedModelSource) return;
		modelServicesBusy = true;
		try {
			await api.deleteOperatorModelSource(selectedModelSource.id);
			modelConfirmAction = null;
			selectedModelSourceId = null;
			modelSheetView = 'list';
			await loadModelCatalog();
			toast.success('模型服务已删除');
		} catch (error) {
			modelServicesError = errorMessage(error);
		} finally {
			modelServicesBusy = false;
		}
	}

	async function makeDefaultModel(modelId: string) {
		if (!selectedModelSource) return;
		modelServicesBusy = true;
		try {
			await api.setOperatorDefaultModel(selectedModelSource.id, modelId);
			await loadModelCatalog();
			selectedModelKey = `${selectedModelSource.id}:${modelId}`;
			toast.success('默认模型已更新');
		} catch (error) {
			modelServicesError = errorMessage(error);
		} finally {
			modelServicesBusy = false;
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
		const model = detail.currentModel ?? modelCatalog?.defaultModel;
		selectedModelKey = model ? `${model.sourceId}:${model.modelId}` : '';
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
		if (!availableModels.length) {
			toast.error('未配置可用模型');
			openModelServices();
			return;
		}
		if (!active?.sidecar.available) {
			toast.error('模型服务不可用');
			openModelServices();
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

	function modelStatusLabel(status: string): string {
		const labels: Record<string, string> = {
			ready: '正常',
			rate_limited: '限流',
			auth_expired: '登录失效',
			error: '错误',
			disabled: '已停用',
			unconnected: '未连接',
			needs_login: '等待登录'
		};
		return labels[status] ?? status;
	}

	function modelSourceIcon(kind: string) {
		if (kind === 'eta_gateway') return ServerCogIcon;
		if (kind === 'codex') return CodeIcon;
		if (kind === 'grok') return SparkleIcon;
		if (kind === 'deepseek') return BrainIcon;
		if (kind === 'moonshot_cn' || kind === 'moonshot_intl') return MoonIcon;
		if (kind === 'openrouter') return RouteIcon;
		if (kind === 'kimi_coding') return CodeIcon;
		if (kind === 'glm_cn' || kind === 'glm_global') return GemIcon;
		if (kind === 'google_ai') return CloudIcon;
		if (kind === 'opencode_zen') return TerminalIcon;
		return GlobeIcon;
	}

	function toggleWizardModel(modelId: string) {
		wizardModels = wizardModels.includes(modelId)
			? wizardModels.filter((model) => model !== modelId)
			: [...wizardModels, modelId];
		if (!wizardModels.includes(wizardDefaultModel)) {
			wizardDefaultModel = wizardModels[0] ?? '';
		}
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
			{#if (active?.sidecar.available ?? bootstrap?.sidecar.available) && availableModels.length}
				<span class="status-dot status-dot--ready"></span>
			{:else}
				<span class="status-dot status-dot--offline"></span>
			{/if}
			<label class="operator-model-select">
				<span>当前模型</span>
				<select
					bind:value={selectedModelKey}
					disabled={!active || !availableModels.length}
					onchange={selectConversationModel}
					title="选择当前对话使用的模型"
				>
					<option value="">{availableModels.length ? '跟随默认模型' : '未配置可用模型'}</option>
					{#each availableModels as model (model.key)}
						<option value={model.key}>{model.sourceName} · {model.modelName}</option>
					{/each}
				</select>
			</label>
			<button
				class="operator-model-service-button"
				type="button"
				title="模型服务"
				aria-label="模型服务"
				onclick={() => openModelServices()}
			>
				<ServerCogIcon />
				<span>模型服务</span>
			</button>
			{#if (bootstrap?.riskCooldownSeconds ?? 0) > 0}
				<span class="operator-chip operator-chip--danger">
					冷却 {bootstrap?.riskCooldownSeconds}s
				</span>
			{/if}
		</div>
	</header>

	{#if !(active?.sidecar.available ?? bootstrap?.sidecar.available) || !availableModels.length}
		<div class="operator-unavailable">
			<CircleAlertIcon />
			<div>
				<strong>快捷操作不可用</strong>
				<p>
					{!availableModels.length
						? '尚未配置可用模型，请先添加模型服务。'
						: (bootstrap?.sidecar.reason ?? '正在检查本地 sidecar 配置。')}
				</p>
				<p>
					Eta provider 未发现。已探测 Eta agentd 的 provider/session RPC；当前协议没有 llm chat
					RPC， 因此适配层直接读取本地 provider 配置，且不会暴露 API key。
				</p>
				<button class="text-action" type="button" onclick={() => openModelServices()}>
					打开模型服务配置
				</button>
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
					disabled={!active || !active.sidecar.available || !availableModels.length || sending}
					onkeydown={(event) => {
						if ((event.ctrlKey || event.metaKey) && event.key === 'Enter') sendMessage();
					}}></textarea>
				<div class="operator-composer__actions">
					<span>{draft.length}/2000</span>
					<button
						type="button"
						class="send-button"
						disabled={!active ||
							!draft.trim() ||
							sending ||
							!active?.sidecar.available ||
							!availableModels.length}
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

	<Sheet.Root bind:open={modelServicesOpen}>
		<Sheet.Content side="right" class="operator-model-services-sheet">
			<div class="model-services">
				<header class="model-services__head">
					<div class="model-services__heading">
						{#if modelSheetView !== 'list'}
							<button
								class="icon-action"
								type="button"
								title="返回模型服务"
								onclick={() => {
									if (modelSheetView === 'wizard' && wizardStep > 1) {
										backModelWizard();
									} else {
										modelSheetView = 'list';
										wizardError = '';
									}
								}}
							>
								<ArrowLeftIcon />
							</button>
						{/if}
						<div>
							<Sheet.Title>
								{#if modelSheetView === 'wizard'}
									添加来源
								{:else if modelSheetView === 'detail'}
									{selectedModelSource?.name ?? '模型服务详情'}
								{:else}
									模型服务
									<span class="model-services__count">{modelCatalog?.sources.length ?? 0}</span>
								{/if}
							</Sheet.Title>
							{#if modelSheetView === 'wizard'}
								<Sheet.Description>
									第 {wizardStep} 步，共 3 步
								</Sheet.Description>
							{:else}
								<Sheet.Description>
									{modelSheetView === 'detail'
										? selectedModelSource?.statusDetail || '查看模型与连接状态'
										: '管理模型来源与默认模型'}
								</Sheet.Description>
							{/if}
						</div>
					</div>
					<div class="model-services__head-actions">
						{#if modelSheetView === 'list'}
							<button class="primary-action" type="button" onclick={startModelWizard}>
								<PlusIcon />
								添加来源
							</button>
						{/if}
					</div>
				</header>

				{#if modelServicesError}
					<div class="model-services__error">
						<CircleAlertIcon />
						<span>{modelServicesError}</span>
						{#if modelSheetView === 'detail'}
							<button class="text-action" type="button" onclick={testModelSource}>重试</button>
						{/if}
					</div>
				{/if}

				<div class="model-services__body">
					{#if modelSheetView === 'list'}
						{#if modelServicesBusy && !modelCatalog}
							<div class="operator-loading"><LoaderCircleIcon class="spin" /> 加载模型服务</div>
						{:else if !modelCatalog?.sources.length}
							<div class="operator-empty operator-empty--center">
								<ServerCogIcon />
								<p>尚未配置模型服务</p>
								<button class="primary-action" type="button" onclick={startModelWizard}>
									<PlusIcon />
									添加来源
								</button>
							</div>
						{:else}
							<div class="model-source-list">
								{#each modelCatalog.sources as source (source.id)}
									{@const Icon = modelSourceIcon(source.kind)}
									<button
										type="button"
										class="model-source-row"
										class:is-disabled={!source.enabled}
										onclick={() => openModelSource(source.id)}
									>
										<span class="model-source-row__icon"><Icon /></span>
										<span class="model-source-row__main">
											<strong>{source.name}</strong>
											<small
												>{source.modelCount} 个模型 · {source.quotaSummary ||
													'未提供额度信息'}</small
											>
										</span>
										<span
											class="model-status model-status--{source.status}"
											title={source.statusDetail}
										>
											{modelStatusLabel(source.status)}
										</span>
										<span class="model-source-row__checked">
											{source.lastCheckedAt ? formatTime(source.lastCheckedAt) : '尚未检查'}
										</span>
										<ChevronRightIcon />
									</button>
								{/each}
							</div>
						{/if}
					{:else if modelSheetView === 'wizard'}
						{#if wizardStep === 1}
							<div class="preset-groups">
								{#each wizardGroups.filter((group) => group.presets.length) as group (group.key)}
									<section class="preset-group">
										<h3>{group.label}</h3>
										<div class="preset-list">
											{#each group.presets as preset (preset.key)}
												{@const Icon = modelSourceIcon(preset.key)}
												<button
													type="button"
													class="preset-row"
													onclick={() => chooseModelPreset(preset)}
												>
													<span class="model-source-row__icon"><Icon /></span>
													<span>
														<strong>{preset.name}</strong>
														<small>{preset.description}</small>
													</span>
													<ChevronRightIcon />
												</button>
											{/each}
										</div>
									</section>
								{/each}
							</div>
						{:else if wizardStep === 2 && wizardPreset}
							{@const Icon = modelSourceIcon(wizardPreset.key)}
							<div class="model-connect">
								<div class="model-connect__identity">
									<span class="model-source-row__icon"><Icon /></span>
									<div>
										<strong>{wizardPreset.name}</strong>
										<p>{wizardPreset.description}</p>
									</div>
								</div>

								<label class="model-field">
									<span>Base URL</span>
									<input bind:value={wizardBaseUrl} placeholder="https://api.example.com/v1" />
								</label>
								<label class="model-field">
									<span>API Key</span>
									<input
										bind:value={wizardApiKey}
										type="password"
										autocomplete="new-password"
										placeholder="保存后只显示掩码"
									/>
								</label>
								<label class="model-field">
									<span>模型 ID（可手填逗号分隔）</span>
									<input
										bind:value={wizardManualModels}
										placeholder={wizardPreset.defaultModel || 'model-id'}
									/>
								</label>
								<div class="model-test-row">
									<button
										class="secondary-action"
										type="button"
										disabled={wizardBusy}
										onclick={testWizardConnection}
									>
										{#if wizardBusy}<LoaderCircleIcon class="spin" />{/if}
										<RefreshCwIcon />
										测试连接
									</button>
									{#if wizardDiscovery}
										<span class="model-test-status" class:is-success={wizardDiscovery.success}>
											{wizardDiscovery.message}
										</span>
									{/if}
								</div>
							</div>
						{:else if wizardStep === 3}
							<div class="model-catalog-step">
								<div>
									<h3>选择模型</h3>
									<p>选择要加入当前来源的模型，并设置默认模型。</p>
								</div>
								<div class="model-choice-list">
									{#each wizardModels as modelId (modelId)}
										<label class="model-choice">
											<input
												type="checkbox"
												checked={wizardModels.includes(modelId)}
												onchange={() => toggleWizardModel(modelId)}
											/>
											<span>
												<strong>{modelId}</strong>
												<small>模型 ID</small>
											</span>
										</label>
									{/each}
								</div>
								<label class="model-field">
									<span>默认模型</span>
									<select bind:value={wizardDefaultModel}>
										{#each wizardModels as modelId (modelId)}
											<option value={modelId}>{modelId}</option>
										{/each}
									</select>
								</label>
							</div>
						{/if}

						{#if wizardError}
							<div class="model-services__error">
								<CircleAlertIcon />
								<span>{wizardError}</span>
								{#if wizardStep === 2}
									<button class="text-action" type="button" onclick={testWizardConnection}>
										重试
									</button>
								{/if}
							</div>
						{/if}

						<footer class="model-wizard__footer">
							<button
								class="secondary-action"
								type="button"
								onclick={() => {
									modelServicesOpen = false;
									resetModelWizard();
								}}
							>
								取消
							</button>
							<div>
								{#if wizardStep > 1}
									<button class="secondary-action" type="button" onclick={backModelWizard}>
										<ArrowLeftIcon />
										返回
									</button>
								{/if}
								{#if wizardStep < 3}
									<button
										class="primary-action"
										type="button"
										disabled={wizardBusy || (wizardStep === 1 && !wizardPreset)}
										onclick={nextModelWizard}
									>
										下一步
										<ArrowRightIcon />
									</button>
								{:else}
									<button
										class="primary-action"
										type="button"
										disabled={wizardBusy || !wizardModels.length}
										onclick={completeModelWizard}
									>
										{#if wizardBusy}<LoaderCircleIcon class="spin" />{/if}
										完成
									</button>
								{/if}
							</div>
						</footer>
					{:else if selectedModelSource}
						<div class="model-detail">
							<div class="model-detail__status">
								<span class="model-status model-status--{selectedModelSource.status}">
									{modelStatusLabel(selectedModelSource.status)}
								</span>
								<div>
									<strong>{selectedModelSource.statusDetail}</strong>
									<p>
										{selectedModelSource.baseUrl}
										{#if selectedModelSource.maskedSecret}
											· {selectedModelSource.maskedSecret}
										{/if}
									</p>
								</div>
							</div>

							<div class="model-detail__actions">
								<button
									class="secondary-action"
									type="button"
									disabled={modelServicesBusy}
									onclick={selectedModelSource.kind === 'eta_gateway'
										? refreshEtaGateway
										: testModelSource}
								>
									<RefreshCwIcon />
									{selectedModelSource.kind === 'eta_gateway' ? '同步 Eta' : '测试连接'}
								</button>
								<button
									class="secondary-action"
									type="button"
									disabled={modelServicesBusy || selectedModelSource.kind === 'eta_gateway'}
									onclick={refreshModelSource}
								>
									<RefreshCwIcon />
									刷新模型
								</button>
								{#if selectedModelSource.kind !== 'eta_gateway'}
									<button
										class="secondary-action"
										type="button"
										onclick={() =>
											(modelConfirmAction = selectedModelSource.enabled ? 'disable' : null)}
									>
										{selectedModelSource.enabled ? '停用' : '启用'}
									</button>
									<button
										class="danger-action"
										type="button"
										onclick={() => (modelConfirmAction = 'delete')}
									>
										<Trash2Icon />
										删除
									</button>
								{/if}
							</div>

							{#if !selectedModelSource.enabled && selectedModelSource.kind !== 'eta_gateway'}
								<button class="text-action" type="button" onclick={() => setSourceEnabled(true)}>
									启用此来源
								</button>
							{/if}

							{#if modelConfirmAction}
								<div class="model-confirm">
									<CircleAlertIcon />
									<span>
										{modelConfirmAction === 'delete'
											? '删除后无法恢复，确认删除该模型服务？'
											: '停用后该来源不能用于新任务，确认停用？'}
									</span>
									<button
										class="danger-action"
										type="button"
										onclick={modelConfirmAction === 'delete'
											? deleteModelSource
											: () => setSourceEnabled(false)}
									>
										确认
									</button>
									<button
										class="secondary-action"
										type="button"
										onclick={() => (modelConfirmAction = null)}
									>
										取消
									</button>
								</div>
							{/if}

							{#if selectedModelSource.kind === 'eta_gateway'}
								<section class="model-detail__section">
									<header>
										<h3>Eta Gateway</h3>
										<span>{modelCatalog?.etaGateway.ready ? '就绪' : '不可用'}</span>
									</header>
									<div class="eta-status-grid">
										<div>
											<small>账号状态</small>
											<strong>{modelCatalog?.etaGateway.accountStatus ?? '状态未知'}</strong>
										</div>
										<div>
											<small>配额</small>
											<strong>{modelCatalog?.etaGateway.quotaSummary ?? '无额度信息'}</strong>
										</div>
										<div>
											<small>上次检查</small>
											<strong>
												{modelCatalog?.etaGateway.checkedAt
													? formatTime(modelCatalog.etaGateway.checkedAt)
													: '尚未检查'}
											</strong>
										</div>
									</div>
									<p class="eta-chain-note">
										Bili Eye → 受 token 保护的 Eta adapter → Eta llm provider → CPA。Bili Eye
										不读取或保存 CPA 随机 /v1 key。
									</p>
								</section>

								<section class="model-detail__section">
									<header>
										<h3>已连接账号</h3>
										<span>{modelCatalog?.etaGateway.connections.length ?? 0} 个</span>
									</header>
									<div class="eta-account-list">
										{#each modelCatalog?.etaGateway.connections ?? [] as connection (connection.id)}
											<div class="eta-account-row" class:is-disabled={!connection.enabled}>
												<span class="model-source-row__icon"><KeyRoundIcon /></span>
												<span class="eta-account-row__main">
													<strong>{connection.name}</strong>
													<small>{connection.connector} · {connection.detail}</small>
												</span>
												<span class="model-status model-status--{connection.status}">
													{modelStatusLabel(connection.status)}
												</span>
												<button
													class="text-action"
													type="button"
													disabled={etaConnectionBusy === connection.id}
													onclick={() =>
														setEtaConnectionEnabled(connection.id, !connection.enabled)}
												>
													{connection.enabled ? '停用' : '启用'}
												</button>
												<button
													class="text-action"
													type="button"
													disabled={etaConnectionBusy === connection.connector}
													onclick={() => startEtaLogin(connection.connector)}
												>
													重新登录
												</button>
												<button
													class="text-action"
													type="button"
													onclick={() => (etaConnectionConfirm = connection.id)}
												>
													移除
												</button>
											</div>
										{:else}
											<div class="operator-empty">Eta gateway 尚未连接账号</div>
										{/each}
									</div>
									{#if etaConnectionConfirm}
										<div class="model-confirm">
											<CircleAlertIcon />
											<span>删除后需要在 Eta gateway 重新登录，确认移除该账号？</span>
											<button
												class="danger-action"
												type="button"
												disabled={etaConnectionBusy === etaConnectionConfirm}
												onclick={() => removeEtaConnection(etaConnectionConfirm!)}
											>
												确认
											</button>
											<button
												class="secondary-action"
												type="button"
												onclick={() => (etaConnectionConfirm = null)}
											>
												取消
											</button>
										</div>
									{/if}
								</section>

								<section class="model-detail__section">
									<header>
										<h3>添加账号</h3>
										<span>由 Eta gateway 管理</span>
									</header>
									<div class="eta-connector-list">
										{#each modelCatalog?.etaGateway.connectors ?? [] as connector (connector.id)}
											<button
												class="model-directory__row"
												type="button"
												disabled={etaConnectionBusy === connector.id}
												onclick={() => startEtaLogin(connector.id)}
											>
												<span>
													<strong>{connector.name}</strong>
													<small>
														{connector.flow === 'oauth_device'
															? '设备码订阅登录'
															: connector.flow === 'api_key'
																? 'API Key 登录，密钥只提交给 Eta'
																: connector.flow}
													</small>
												</span>
												<span>{connector.flow}</span>
												<span class="text-action">连接</span>
											</button>
										{:else}
											<div class="operator-empty">Eta gateway 未暴露登录 connector</div>
										{/each}
									</div>
								</section>

								{#if etaLogin}
									<div class="eta-login-panel">
										<div>
											<strong>正在连接 {etaLoginConnector || etaLogin.provider}</strong>
											<p>{etaLogin.message}</p>
										</div>
										{#if etaLogin.deviceCode}
											<div class="device-code">
												<code>{etaLogin.deviceCode}</code>
												{#if etaLogin.verificationUrl}
													<a href={etaLogin.verificationUrl} target="_blank" rel="noreferrer">
														打开验证页面
													</a>
												{/if}
											</div>
										{/if}
										{#if modelCatalog?.etaGateway.connectors.find((item) => item.id === etaLoginConnector)?.flow === 'api_key'}
											<label class="model-field">
												<span>API Key（只提交给 Eta gateway）</span>
												<input
													bind:value={etaLoginApiKey}
													type="password"
													autocomplete="new-password"
													placeholder="不会保存到 Bili Eye"
												/>
											</label>
										{/if}
										<div class="model-test-row">
											<button
												class="secondary-action"
												type="button"
												disabled={etaConnectionBusy !== null}
												onclick={pollEtaLogin}
											>
												<RefreshCwIcon />
												检查状态
											</button>
											{#if modelCatalog?.etaGateway.connectors.find((item) => item.id === etaLoginConnector)?.flow === 'api_key'}
												<button
													class="primary-action"
													type="button"
													disabled={!etaLoginApiKey.trim() || etaConnectionBusy !== null}
													onclick={submitEtaApiKey}
												>
													提交凭据
												</button>
											{/if}
											<button class="text-action" type="button" onclick={cancelEtaLogin}>
												取消
											</button>
										</div>
									</div>
								{/if}
							{/if}

							<section class="model-detail__section">
								<header>
									<h3>模型目录</h3>
									<span>{selectedModelSource.models.length} 个</span>
								</header>
								<div class="model-directory">
									{#each selectedModelSource.models as model (model.id)}
										<button
											type="button"
											class="model-directory__row"
											class:is-default={model.isDefault}
											onclick={() => makeDefaultModel(model.modelId)}
										>
											<span>
												<strong>{model.displayName}</strong>
												<small>{model.modelId}</small>
											</span>
											<span>
												{model.contextWindow ? `${model.contextWindow} context` : 'Context 未声明'}
											</span>
											{#if model.isDefault}
												<span class="model-status model-status--ready">默认</span>
											{:else}
												<span class="text-action">设为默认</span>
											{/if}
										</button>
									{:else}
										<div class="operator-empty">暂无模型，先刷新或重新配置来源</div>
									{/each}
								</div>
							</section>

							{#if selectedModelSource.maskedSecret}
								<section class="model-detail__section">
									<header>
										<h3>更新密钥</h3>
										<code>{selectedModelSource.maskedSecret}</code>
									</header>
									<div class="model-key-update">
										<input
											bind:value={detailNewKey}
											type="password"
											autocomplete="new-password"
											placeholder="输入新密钥"
										/>
										<button
											class="secondary-action"
											type="button"
											disabled={!detailNewKey.trim() || modelServicesBusy}
											onclick={updateModelSourceKey}
										>
											更新
										</button>
									</div>
								</section>
							{/if}
						</div>
					{/if}
				</div>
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

	.operator-model-select {
		display: inline-flex;
		align-items: center;
		gap: 7px;
		min-width: 0;
	}

	.operator-model-select > span {
		font-size: 0.68rem;
	}

	.operator-model-select select {
		height: 29px;
		max-width: 220px;
		border: 1px solid var(--color-rule);
		border-radius: var(--radius-control);
		background: var(--color-plate);
		padding: 0 25px 0 8px;
		color: var(--color-ink);
		font: 500 0.7rem var(--font-body);
	}

	.operator-model-service-button {
		display: inline-flex;
		height: 29px;
		align-items: center;
		gap: 6px;
		border: 1px solid var(--color-rule);
		border-radius: var(--radius-control);
		background: var(--color-paper-2);
		padding: 0 9px;
		color: var(--color-ink-2);
		font-size: 0.7rem;
		font-weight: 650;
	}

	.operator-model-service-button:hover {
		border-color: var(--color-accent);
		color: var(--color-accent);
	}

	.operator-model-service-button :global(svg) {
		width: 14px;
		height: 14px;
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

	:global(.operator-model-services-sheet) {
		width: min(90vw, 860px) !important;
		max-width: none;
		padding: 0;
		background: var(--color-paper);
	}

	.model-services {
		display: flex;
		height: 100%;
		min-height: 0;
		flex-direction: column;
	}

	.model-services__head {
		display: flex;
		flex: 0 0 auto;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-md);
		min-height: 72px;
		padding: 14px 52px 13px 18px;
		border-bottom: 1px solid var(--color-rule);
		background: var(--color-plate);
	}

	.model-services__heading {
		display: flex;
		align-items: center;
		gap: 9px;
		min-width: 0;
	}

	.model-services__heading :global([data-slot='sheet-title']) {
		font-family: var(--font-display);
		font-size: var(--text-xl);
	}

	.model-services__heading :global([data-slot='sheet-description']) {
		margin-top: 2px;
		font-size: var(--text-xs);
	}

	.model-services__count {
		display: inline-grid;
		min-width: 22px;
		height: 22px;
		place-items: center;
		margin-left: 6px;
		border-radius: var(--radius-pill);
		background: var(--color-paper-3);
		font-size: 0.68rem;
		font-weight: 700;
	}

	.model-services__head-actions {
		display: flex;
		align-items: center;
		gap: 7px;
		flex-shrink: 0;
	}

	.model-services__body {
		flex: 1;
		min-height: 0;
		overflow-y: auto;
		overscroll-behavior: contain;
		padding: 0 18px 22px;
	}

	.model-services__error {
		display: flex;
		align-items: center;
		gap: 8px;
		margin: 12px 18px 0;
		padding: 9px 11px;
		border: 1px solid var(--status-failed);
		border-radius: var(--radius-control);
		background: var(--status-failed-soft);
		color: var(--status-failed-ink);
		font-size: var(--text-xs);
	}

	.model-services__error :global(svg) {
		width: 16px;
		height: 16px;
		flex: none;
	}

	.model-source-list {
		display: grid;
	}

	.model-source-row {
		display: grid;
		grid-template-columns: 36px minmax(160px, 1.5fr) auto minmax(92px, 0.7fr) 18px;
		align-items: center;
		gap: 12px;
		width: 100%;
		min-height: 68px;
		padding: 11px 4px;
		border-bottom: 1px solid var(--color-rule-2);
		background: transparent;
		color: var(--color-ink);
		text-align: left;
	}

	.model-source-row:hover {
		background: var(--color-paper-2);
		color: var(--color-ink);
	}

	.model-source-row.is-disabled {
		opacity: 0.74;
	}

	.model-source-row__icon {
		display: grid;
		width: 34px;
		height: 34px;
		place-items: center;
		border: 1px solid var(--color-rule);
		border-radius: var(--radius-control);
		background: var(--color-plate);
		color: var(--color-accent);
	}

	.model-source-row__icon :global(svg) {
		width: 17px;
		height: 17px;
	}

	.model-source-row__main {
		display: grid;
		gap: 3px;
		min-width: 0;
	}

	.model-source-row__main strong,
	.model-source-row__main small {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	.model-source-row__main strong {
		font-size: var(--text-sm);
	}

	.model-source-row__main small,
	.model-source-row__checked {
		color: var(--color-muted);
		font-size: 0.69rem;
	}

	.model-source-row__checked {
		text-align: right;
	}

	.model-source-row > :global(svg) {
		width: 15px;
		height: 15px;
		color: var(--color-muted);
	}

	.model-status {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		min-height: 23px;
		padding: 2px 8px;
		border: 1px solid var(--color-rule);
		border-radius: var(--radius-pill);
		background: var(--status-neutral-soft);
		color: var(--status-neutral-ink);
		font-size: 0.68rem;
		font-weight: 650;
		white-space: nowrap;
	}

	.model-status--ready {
		border-color: var(--status-complete);
		background: var(--status-complete-soft);
		color: var(--status-complete-ink);
	}

	.model-status--rate_limited,
	.model-status--needs_login,
	.model-status--unconnected {
		border-color: var(--status-waiting);
		background: var(--status-waiting-soft);
		color: var(--status-waiting-ink);
	}

	.model-status--auth_expired,
	.model-status--error {
		border-color: var(--status-failed);
		background: var(--status-failed-soft);
		color: var(--status-failed-ink);
	}

	.model-status--disabled {
		background: var(--status-neutral-soft);
		color: var(--status-neutral-ink);
	}

	.preset-groups {
		display: grid;
		gap: 18px;
		padding-top: 16px;
	}

	.preset-group h3,
	.model-catalog-step h3,
	.model-detail__section h3 {
		margin: 0;
		color: var(--color-muted);
		font-size: 0.68rem;
		font-weight: 750;
		letter-spacing: 0.08em;
		text-transform: uppercase;
	}

	.preset-list {
		display: grid;
		margin-top: 5px;
		border: 1px solid var(--color-rule-2);
		border-radius: var(--radius-card);
		overflow: hidden;
	}

	.preset-row {
		display: grid;
		grid-template-columns: 34px minmax(0, 1fr) 16px;
		align-items: center;
		gap: 11px;
		min-height: 58px;
		padding: 9px 11px;
		border-bottom: 1px solid var(--color-rule-2);
		background: var(--color-plate);
		color: var(--color-ink);
		text-align: left;
	}

	.preset-row:last-child {
		border-bottom: 0;
	}

	.preset-row:hover {
		background: var(--color-paper-2);
		color: var(--color-ink);
	}

	.preset-row > span:nth-child(2) {
		display: grid;
		gap: 2px;
		min-width: 0;
	}

	.preset-row strong {
		font-size: var(--text-sm);
	}

	.preset-row small {
		overflow: hidden;
		color: var(--color-muted);
		font-size: 0.7rem;
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	.preset-row > :global(svg) {
		width: 15px;
		height: 15px;
		color: var(--color-muted);
	}

	.model-connect,
	.model-catalog-step,
	.model-detail {
		display: grid;
		gap: 14px;
		padding-top: 18px;
	}

	.model-connect__identity {
		display: flex;
		align-items: center;
		gap: 11px;
	}

	.model-connect__identity p,
	.model-connect__notice p,
	.model-catalog-step p,
	.model-detail__status p {
		margin: 3px 0 0;
		color: var(--color-muted);
		font-size: var(--text-xs);
		line-height: 1.55;
	}

	.model-connect__notice {
		display: flex;
		gap: 10px;
		padding: 12px;
		border: 1px solid var(--color-rule);
		border-radius: var(--radius-card);
		background: var(--color-paper-2);
	}

	.model-connect__notice :global(svg) {
		width: 18px;
		height: 18px;
		flex: none;
		color: var(--color-accent);
	}

	.model-field {
		display: grid;
		gap: 5px;
	}

	.model-field > span {
		color: var(--color-muted);
		font-size: 0.68rem;
		font-weight: 650;
	}

	.model-field input,
	.model-field select,
	.model-key-update input {
		height: 36px;
		width: 100%;
		border: 1px solid var(--color-rule);
		border-radius: var(--radius-control);
		background: var(--color-plate);
		padding: 0 10px;
		color: var(--color-ink);
		font: 400 var(--text-sm) var(--font-body);
	}

	.model-field input:focus,
	.model-field select:focus,
	.model-key-update input:focus {
		border-color: var(--color-focus);
		outline: 2px solid color-mix(in oklab, var(--color-focus) 20%, transparent);
	}

	.model-test-row {
		display: flex;
		align-items: center;
		gap: 10px;
		flex-wrap: wrap;
	}

	.model-test-status {
		color: var(--status-failed-ink);
		font-size: var(--text-xs);
	}

	.model-test-status.is-success {
		color: var(--status-complete-ink);
	}

	.device-code {
		display: flex;
		align-items: center;
		gap: 12px;
		padding: 10px 12px;
		border: 1px solid var(--status-waiting);
		border-radius: var(--radius-control);
		background: var(--status-waiting-soft);
	}

	.device-code code {
		font-size: var(--text-lg);
		font-weight: 750;
		letter-spacing: 0.1em;
	}

	.device-code a {
		color: var(--color-accent);
		font-size: var(--text-xs);
		text-decoration: underline;
	}

	.model-choice-list,
	.model-directory {
		display: grid;
		border: 1px solid var(--color-rule-2);
		border-radius: var(--radius-card);
		overflow: hidden;
	}

	.model-choice {
		display: grid;
		grid-template-columns: 24px minmax(0, 1fr);
		align-items: center;
		gap: 8px;
		padding: 10px 12px;
		border-bottom: 1px solid var(--color-rule-2);
		background: var(--color-plate);
		color: var(--color-ink);
	}

	.model-choice:last-child {
		border-bottom: 0;
	}

	.model-choice input {
		accent-color: var(--color-accent);
	}

	.model-choice span {
		display: grid;
		gap: 2px;
	}

	.model-choice small {
		color: var(--color-muted);
		font-size: 0.68rem;
	}

	.model-wizard__footer {
		position: sticky;
		bottom: 0;
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 10px;
		margin: 18px -18px -22px;
		padding: 12px 18px;
		border-top: 1px solid var(--color-rule);
		background: var(--color-plate);
	}

	.model-wizard__footer > div {
		display: flex;
		gap: 7px;
	}

	.model-detail__status {
		display: flex;
		align-items: flex-start;
		gap: 10px;
		padding: 11px 12px;
		border: 1px solid var(--color-rule-2);
		border-radius: var(--radius-card);
		background: var(--color-paper-2);
	}

	.model-detail__actions {
		display: flex;
		flex-wrap: wrap;
		gap: 7px;
	}

	.eta-status-grid {
		display: grid;
		grid-template-columns: repeat(3, minmax(0, 1fr));
		gap: 1px;
		border: 1px solid var(--color-rule-2);
		border-radius: var(--radius-card);
		overflow: hidden;
		background: var(--color-rule-2);
	}

	.eta-status-grid > div {
		display: grid;
		gap: 4px;
		min-width: 0;
		padding: 10px 11px;
		background: var(--color-plate);
	}

	.eta-status-grid small {
		color: var(--color-muted);
		font-size: 0.66rem;
	}

	.eta-status-grid strong {
		overflow-wrap: anywhere;
		font-size: var(--text-xs);
		font-weight: 650;
	}

	.eta-chain-note {
		margin: 0;
		padding: 9px 10px;
		border-left: 2px solid var(--color-accent);
		background: var(--color-paper-2);
		color: var(--color-muted);
		font-size: 0.7rem;
		line-height: 1.55;
	}

	.eta-account-list,
	.eta-connector-list {
		display: grid;
		border: 1px solid var(--color-rule-2);
		border-radius: var(--radius-card);
		overflow: hidden;
	}

	.eta-account-row {
		display: grid;
		grid-template-columns: 34px minmax(0, 1fr) auto auto auto auto;
		align-items: center;
		gap: 8px;
		padding: 9px 10px;
		border-bottom: 1px solid var(--color-rule-2);
		background: var(--color-plate);
	}

	.eta-account-row:last-child {
		border-bottom: 0;
	}

	.eta-account-row.is-disabled {
		opacity: 0.7;
	}

	.eta-account-row__main {
		display: grid;
		gap: 2px;
		min-width: 0;
	}

	.eta-account-row__main strong,
	.eta-account-row__main small {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	.eta-account-row__main strong {
		font-size: var(--text-sm);
	}

	.eta-account-row__main small {
		color: var(--color-muted);
		font-size: 0.68rem;
	}

	.eta-login-panel {
		display: grid;
		gap: 10px;
		padding: 12px;
		border: 1px solid var(--color-rule);
		border-radius: var(--radius-card);
		background: var(--color-paper-2);
	}

	.eta-login-panel p {
		margin: 3px 0 0;
		color: var(--color-muted);
		font-size: var(--text-xs);
		line-height: 1.5;
	}

	.model-confirm {
		display: flex;
		align-items: center;
		gap: 8px;
		padding: 10px;
		border: 1px solid var(--status-failed);
		border-radius: var(--radius-card);
		background: var(--status-failed-soft);
		color: var(--status-failed-ink);
		font-size: var(--text-xs);
	}

	.model-confirm :global(svg) {
		width: 16px;
		height: 16px;
		flex: none;
	}

	.model-detail__section {
		display: grid;
		gap: 8px;
		padding-top: 12px;
		border-top: 1px solid var(--color-rule-2);
	}

	.model-detail__section > header {
		display: flex;
		align-items: center;
		justify-content: space-between;
	}

	.model-detail__section > header span,
	.model-detail__section > header code {
		color: var(--color-muted);
		font-size: 0.68rem;
	}

	.model-directory__row {
		display: grid;
		grid-template-columns: minmax(0, 1fr) auto auto;
		align-items: center;
		gap: 10px;
		min-height: 50px;
		padding: 8px 11px;
		border-bottom: 1px solid var(--color-rule-2);
		background: var(--color-plate);
		color: var(--color-ink);
		text-align: left;
	}

	.model-directory__row:last-child {
		border-bottom: 0;
	}

	.model-directory__row:hover,
	.model-directory__row.is-default {
		background: var(--color-paper-2);
		color: var(--color-ink);
	}

	.model-directory__row > span:first-child {
		display: grid;
		gap: 2px;
		min-width: 0;
	}

	.model-directory__row strong,
	.model-directory__row small {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	.model-directory__row strong {
		font-size: var(--text-xs);
	}

	.model-directory__row small,
	.model-directory__row > span:nth-child(2) {
		color: var(--color-muted);
		font-size: 0.68rem;
	}

	.model-key-update {
		display: grid;
		grid-template-columns: minmax(0, 1fr) auto;
		gap: 7px;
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
			gap: 5px;
			font-size: 0.68rem;
			white-space: nowrap;
		}

		.operator-model-select > span {
			display: none;
		}

		.operator-model-select select {
			max-width: 132px;
		}

		.operator-model-service-button {
			width: 30px;
			padding: 0;
			justify-content: center;
		}

		.operator-model-service-button span {
			display: none;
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

		:global(.operator-model-services-sheet) {
			width: 100vw !important;
			max-width: 100vw;
		}

		.model-services__head {
			align-items: flex-start;
			flex-direction: column;
			gap: 10px;
			padding: 13px 52px 12px 14px;
		}

		.model-services__head-actions {
			width: 100%;
		}

		.model-services__head-actions button {
			flex: 1;
		}

		.model-services__body {
			padding: 0 12px 18px;
		}

		.model-source-row {
			grid-template-columns: 34px minmax(0, 1fr) auto 16px;
			gap: 8px;
			min-height: 62px;
		}

		.model-source-row__checked {
			display: none;
		}

		.eta-status-grid {
			grid-template-columns: minmax(0, 1fr);
		}

		.eta-account-row {
			grid-template-columns: 32px minmax(0, 1fr) auto;
		}

		.preset-row {
			grid-template-columns: 34px minmax(0, 1fr) 14px;
			padding-inline: 8px;
		}

		.model-wizard__footer {
			margin-inline: -12px;
			padding-inline: 12px;
		}

		.model-directory__row {
			grid-template-columns: minmax(0, 1fr) auto;
		}

		.model-directory__row > span:nth-child(2) {
			display: none;
		}
	}
</style>
