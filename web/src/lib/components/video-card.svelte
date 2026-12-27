<script lang="ts">
	import { onDestroy } from 'svelte';
	import { Button } from '$lib/components/ui/button/index.js';
	import * as AlertDialog from '$lib/components/ui/alert-dialog/index.js';
	import * as DropdownMenu from '$lib/components/ui/dropdown-menu/index.js';
	import { Checkbox } from '$lib/components/ui/checkbox/index.js';
	import { Label } from '$lib/components/ui/label/index.js';
	import type { VideoInfo } from '$lib/types';
	import BrushCleaningIcon from '@lucide/svelte/icons/brush-cleaning';
	import ClockIcon from '@lucide/svelte/icons/clock';
	import EllipsisIcon from '@lucide/svelte/icons/ellipsis';
	import FolderIcon from '@lucide/svelte/icons/folder';
	import HeartIcon from '@lucide/svelte/icons/heart';
	import ImageIcon from '@lucide/svelte/icons/image';
	import InfoIcon from '@lucide/svelte/icons/info';
	import RotateCcwIcon from '@lucide/svelte/icons/rotate-ccw';
	import SquareArrowOutUpRightIcon from '@lucide/svelte/icons/square-arrow-out-up-right';
	import TrashIcon from '@lucide/svelte/icons/trash';
	import TriangleAlertIcon from '@lucide/svelte/icons/triangle-alert';
	import UserIcon from '@lucide/svelte/icons/user';
	import { goto } from '$app/navigation';
	import * as Tooltip from '$lib/components/ui/tooltip/index.js';

	export let video: Omit<VideoInfo, 'bvid'> & { bvid?: string };
	export let source: { type: string; name: string } | null = null;
	export let showActions: boolean = true;
	export let mode: 'default' | 'detail' | 'page' = 'default';
	export let layout: 'ledger' | 'cards' | 'covers' = 'ledger';
	export let index = 0;
	export let customTitle: string = '';
	export let customSubtitle: string = '';
	export let taskNames: string[] = [];
	export let showProgress: boolean = true;
	export let onReset: ((forceReset: boolean) => Promise<void>) | null = null;
	export let onClearAndReset: (() => Promise<void>) | null = null;
	export let resetDialogOpen = false;
	export let clearAndResetDialogOpen = false;
	export let resetting = false;
	export let clearAndResetting = false;

	let forceReset = false;
	let destroyed = false;
	onDestroy(() => {
		destroyed = true;
	});

	function getStatusText(status: number): string {
		if (status === 7) {
			return '已完成';
		} else if (status === 0) {
			return '未开始';
		} else {
			return `失败 ${status} 次`;
		}
	}

	function getSegmentState(status: number): 'complete' | 'waiting' | 'failed' {
		if (status === 7) {
			return 'complete';
		} else if (status === 0) {
			return 'waiting';
		} else {
			return 'failed';
		}
	}

	function getOverallStatus(
		downloadStatus: number[],
		shouldDownload: boolean,
		valid: boolean,
		deletedAt?: string | null,
		retryCode?: number | null
	): {
		text: string;
		tone: 'complete' | 'waiting' | 'failed' | 'neutral' | 'deleted';
	} {
		if (deletedAt) {
			return { text: '已删除', tone: 'deleted' };
		}
		if (!valid) {
			const text = retryCode === 62002 ? '不可见' : retryCode != null ? '待确认' : '失效';
			return { text, tone: 'neutral' };
		}
		if (!shouldDownload) {
			return { text: '跳过', tone: 'neutral' };
		}
		const completed = downloadStatus.filter((status) => status === 7).length;
		const total = downloadStatus.length;
		const failed = downloadStatus.filter((status) => status !== 7 && status !== 0).length;

		if (completed === total) {
			return { text: '完成', tone: 'complete' };
		} else if (failed > 0) {
			return { text: '失败', tone: 'failed' };
		} else {
			return { text: '等待', tone: 'waiting' };
		}
	}

	function getTaskName(index: number): string {
		if (taskNames.length > 0) {
			return taskNames[index] || `任务 ${index + 1}`;
		}
		const defaultTaskNames = [
			'视频封面',
			'视频信息',
			'UP主头像',
			'UP主信息',
			'分页下载',
			'视频数据快照'
		];
		return defaultTaskNames[index] || `任务 ${index + 1}`;
	}

	$: overallStatus = getOverallStatus(
		video.download_status,
		video.should_download,
		video.valid,
		video.deleted_at,
		video.availability_retry_code
	);
	$: completed = video.download_status.filter((status) => status === 7).length;
	$: total = video.download_status.length;

	async function handleReset() {
		const videoId = video.id;
		resetting = true;
		try {
			if (onReset) await onReset(forceReset);
		} finally {
			if (!destroyed && video.id === videoId) {
				resetting = false;
				resetDialogOpen = false;
				forceReset = false;
			}
		}
	}

	async function handleClearAndReset() {
		const videoId = video.id;
		clearAndResetting = true;
		try {
			if (onClearAndReset) await onClearAndReset();
		} finally {
			if (!destroyed && video.id === videoId) {
				clearAndResetting = false;
				clearAndResetDialogOpen = false;
			}
		}
	}

	function handleViewDetail() {
		goto(`/video/${video.id}`);
	}

	$: displayTitle = customTitle || video.name;
	$: displaySubtitle = customSubtitle || video.upper_name;
	$: deletedAtText = video.deleted_at ? new Date(video.deleted_at).toLocaleString() : null;
	$: cardClasses = `${mode === 'default' ? 'video-card--default' : 'video-card--embedded'} video-card--${layout}`;
</script>

<article class={`video-card ${cardClasses}`} data-status={overallStatus.tone}>
	{#if layout === 'covers'}
		<div class="video-card__cover">
			{#if video.cover}
				<img
					src={video.cover}
					alt={`${displayTitle} 封面`}
					width="640"
					height="360"
					loading={index === 0 ? 'eager' : 'lazy'}
					fetchpriority={index === 0 ? 'high' : 'auto'}
					decoding="async"
				/>
			{:else}
				<div class="video-card__cover-fallback" aria-hidden="true">
					<ImageIcon class="size-7" />
				</div>
			{/if}
		</div>
	{/if}

	<div class="video-card__title-cell">
		<div class="video-card__title-stack">
			<h3 class="video-card__title" title={displayTitle}>{displayTitle}</h3>
			{#if displaySubtitle}
				<div class="video-card__upper">
					<UserIcon class="size-3.5 shrink-0" aria-hidden="true" />
					<span title={displaySubtitle}>{displaySubtitle}</span>
				</div>
			{/if}
			{#if deletedAtText}
				<div class="video-card__deleted">
					<TrashIcon class="size-3 shrink-0" aria-hidden="true" />
					<span title={deletedAtText}>确认删除于 {deletedAtText}</span>
				</div>
			{/if}
		</div>
	</div>

	<div class="video-card__source">
		{#if source}
			<span class="video-card__source-tag">
				{#if source.type === 'favorite'}
					<HeartIcon class="size-3.5 shrink-0" aria-hidden="true" />
				{:else if source.type === 'collection'}
					<FolderIcon class="size-3.5 shrink-0" aria-hidden="true" />
				{:else if source.type === 'submission'}
					<UserIcon class="size-3.5 shrink-0" aria-hidden="true" />
				{:else if source.type === 'watch_later'}
					<ClockIcon class="size-3.5 shrink-0" aria-hidden="true" />
				{/if}
				<span title={source.name}>{source.name}</span>
			</span>
		{:else}
			<span class="video-card__source-tag">未记录来源</span>
		{/if}
	</div>

	<div class="video-card__status">
		<span class="video-status" data-tone={overallStatus.tone}>{overallStatus.text}</span>
	</div>

	{#if showProgress}
		<div class="video-card__progress">
			<div class="video-card__progress-label">
				<span>下载进度</span>
				<span>{completed}/{total}</span>
			</div>
			<Tooltip.Root>
				<Tooltip.Trigger
					class="video-progress"
					aria-label={`下载进度 ${completed}/${total}，可查看五项任务状态`}
				>
					{#each video.download_status as status, index (index)}
						<span
							class="video-progress__segment"
							data-segment={getSegmentState(status)}
							aria-hidden="true"
						></span>
					{/each}
				</Tooltip.Trigger>
				<Tooltip.Content>
					<div class="space-y-1">
						{#each video.download_status as status, index (index)}
							<p class="text-xs">{getTaskName(index)}：{getStatusText(status)}</p>
						{/each}
					</div>
				</Tooltip.Content>
			</Tooltip.Root>
		</div>
	{:else}
		<div></div>
	{/if}

	{#if showActions && mode === 'default'}
		<div class="video-card__actions">
			<Button size="sm" variant="outline" onclick={handleViewDetail}>
				<InfoIcon class="mr-1.5 size-3.5" aria-hidden="true" />
				详情
			</Button>

			<DropdownMenu.Root>
				<DropdownMenu.Trigger>
					{#snippet child({ props })}
						<Button {...props} size="sm" variant="outline" aria-label="更多视频操作">
							<EllipsisIcon class="size-4" aria-hidden="true" />
						</Button>
					{/snippet}
				</DropdownMenu.Trigger>
				<DropdownMenu.Content align="end" class="w-48">
					<DropdownMenu.Item onclick={() => (resetDialogOpen = true)}>
						<RotateCcwIcon class="mr-2 size-4" aria-hidden="true" />
						重置
					</DropdownMenu.Item>
					<DropdownMenu.Item onclick={() => (clearAndResetDialogOpen = true)}>
						<BrushCleaningIcon class="mr-2 size-4" aria-hidden="true" />
						清空重置
					</DropdownMenu.Item>
					<DropdownMenu.Item
						onclick={() => window.open(`https://www.bilibili.com/video/${video.bvid}/`, '_blank')}
					>
						<SquareArrowOutUpRightIcon class="mr-2 size-4" aria-hidden="true" />
						在 B 站打开
					</DropdownMenu.Item>
				</DropdownMenu.Content>
			</DropdownMenu.Root>
		</div>
	{:else}
		<div></div>
	{/if}
</article>

<AlertDialog.Root bind:open={resetDialogOpen}>
	<AlertDialog.Content>
		<AlertDialog.Header>
			<AlertDialog.Title>重置视频</AlertDialog.Title>
			<AlertDialog.Description>
				确定要重置视频 <strong>"{displayTitle}"</strong> 的下载状态吗？
				<br />
				此操作会将所有失败状态重置为未开始，<span class="text-destructive font-medium"
					>无法撤销</span
				>。
			</AlertDialog.Description>
		</AlertDialog.Header>

		<div class="space-y-4 py-4">
			<div class="warning-callout">
				<div class="warning-callout__head">
					<TriangleAlertIcon class="size-4" aria-hidden="true" />
					<Checkbox id={`force-reset-${video.id}`} bind:checked={forceReset} />
					<Label for={`force-reset-${video.id}`}>强制重置</Label>
				</div>
				<p>
					除重置失败状态外还会检查修复任务状态的标识。版本升级引入新任务时勾选该选项，可以允许旧视频执行新任务。
				</p>
			</div>
		</div>

		<AlertDialog.Footer>
			<AlertDialog.Cancel
				onclick={() => {
					forceReset = false;
				}}>取消</AlertDialog.Cancel
			>
			<AlertDialog.Action onclick={handleReset} disabled={resetting}>
				{resetting ? '重置中…' : forceReset ? '确认强制重置' : '确认重置'}
			</AlertDialog.Action>
		</AlertDialog.Footer>
	</AlertDialog.Content>
</AlertDialog.Root>

<AlertDialog.Root bind:open={clearAndResetDialogOpen}>
	<AlertDialog.Content>
		<AlertDialog.Header>
			<AlertDialog.Title>清空重置视频</AlertDialog.Title>
			<AlertDialog.Description>
				确定要清空重置视频 <strong>"{displayTitle}"</strong> 吗？
				<br />
				<br />
				此操作会：
				<ul class="mt-2 ml-4 list-disc space-y-1">
					<li>将视频状态重置为未开始</li>
					<li>删除所有分页信息</li>
					<li class="text-destructive font-medium">删除视频对应的文件夹</li>
				</ul>
				<br />
				该功能可在多页视频变更后手动触发全量更新，执行后<span class="text-destructive font-medium"
					>无法撤销</span
				>。
			</AlertDialog.Description>
		</AlertDialog.Header>

		<AlertDialog.Footer>
			<AlertDialog.Cancel>取消</AlertDialog.Cancel>
			<AlertDialog.Action
				onclick={handleClearAndReset}
				disabled={clearAndResetting}
				class="bg-destructive hover:bg-destructive/90"
			>
				{clearAndResetting ? '清空重置中…' : '确认清空重置'}
			</AlertDialog.Action>
		</AlertDialog.Footer>
	</AlertDialog.Content>
</AlertDialog.Root>
