<script lang="ts">
	import CheckIcon from '@lucide/svelte/icons/check';
	import ChevronDownIcon from '@lucide/svelte/icons/chevron-down';
	import EyeIcon from '@lucide/svelte/icons/eye';
	import EyeOffIcon from '@lucide/svelte/icons/eye-off';
	import { Button } from '$lib/components/ui/button/index.js';
	import * as Dialog from '$lib/components/ui/dialog/index.js';
	import { Input } from '$lib/components/ui/input/index.js';
	import { VIDEO_SOURCES } from '$lib/consts';
	import type { VideoSourceOption } from '$lib/types';

	interface Props {
		sources: VideoSourceOption[];
		selection: { type: string; id: string } | null;
		selected?: VideoSourceOption;
		section: 'visible' | 'hidden' | null;
		busy: VideoSourceOption | null;
		disabled: boolean;
		onSelect: (source: VideoSourceOption | null) => void;
		onToggle: (source: VideoSourceOption) => void;
	}

	let {
		sources,
		selection,
		selected,
		section = $bindable(),
		busy,
		disabled,
		onSelect,
		onToggle
	}: Props = $props();
	let search = $state('');
	const hidden = $derived(section === 'hidden');
	const hiddenCount = $derived(sources.filter((source) => source.hidden).length);
	const label = $derived(
		selected
			? `${selected.hidden ? '已隐藏 · ' : ''}${selected.title} · ${selected.name}`
			: selection
				? `${selection.type} #${selection.id}`
				: '全部来源'
	);
	const groups = $derived.by(() => {
		const needle = search.trim().toLowerCase();
		return Object.values(VIDEO_SOURCES)
			.map((group) => ({
				...group,
				items: sources.filter(
					(source) =>
						source.type === group.type &&
						source.hidden === hidden &&
						`${group.title} ${source.name} #${source.id}`.toLowerCase().includes(needle)
				)
			}))
			.filter((group) => group.items.length > 0);
	});

	function changeOpen(open: boolean) {
		search = '';
		section = open ? (selected?.hidden ? 'hidden' : 'visible') : null;
	}

	function choose(source: VideoSourceOption | null) {
		changeOpen(false);
		onSelect(source);
	}
</script>

<div class="flex min-w-0 items-center gap-1">
	<Dialog.Root open={section !== null} onOpenChange={changeOpen}>
		<Dialog.Trigger
			{disabled}
			title={label}
			aria-label={`选择视频来源：${label}`}
			class="bg-background flex h-11 min-w-0 flex-1 items-center justify-between gap-1 rounded-md border px-2 text-xs font-medium disabled:opacity-50 sm:h-8"
		>
			<span class="truncate">{label}</span>
			<ChevronDownIcon class="size-4 shrink-0" aria-hidden="true" />
		</Dialog.Trigger>
		<Dialog.Content
			class="max-h-[90dvh] min-w-0 grid-cols-[minmax(0,1fr)] grid-rows-[auto_auto_auto_minmax(0,1fr)] gap-3 p-4 sm:p-5"
		>
			<Dialog.Header class="pr-6 text-left">
				<Dialog.Title>视频来源</Dialog.Title>
				<Dialog.Description>
					隐藏只影响视频页和批量操作，不会暂停同步或下载。同一视频在其他来源中仍会显示。
				</Dialog.Description>
			</Dialog.Header>
			<div class="flex flex-wrap items-center gap-1">
				<Button
					size="sm"
					variant={hidden ? 'ghost' : 'secondary'}
					aria-pressed={!hidden}
					onclick={() => (section = 'visible')}
				>
					可见 {sources.length - hiddenCount}
				</Button>
				<Button
					size="sm"
					variant={hidden ? 'secondary' : 'ghost'}
					aria-pressed={hidden}
					onclick={() => (section = 'hidden')}
				>
					已隐藏 {hiddenCount}
				</Button>
				{#if selection}
					<Button size="sm" variant="link" class="ml-auto px-1 text-xs" onclick={() => choose(null)}
						>清除筛选</Button
					>
				{/if}
			</div>
			<Input
				type="search"
				aria-label="搜索视频来源"
				placeholder="搜索名称、类型或来源 ID"
				bind:value={search}
			/>
			<div class="max-h-[50dvh] min-h-0 space-y-3 overflow-y-auto overscroll-contain">
				{#each groups as group (group.type)}
					<section>
						<h3 class="text-muted-foreground flex items-center gap-2 px-2 py-1 text-xs font-medium">
							<group.icon class="size-3.5" aria-hidden="true" />
							{group.title}
						</h3>
						{#each group.items as source (source.id)}
							{@const active = selected?.type === source.type && selected.id === source.id}
							{@const changing = busy?.type === source.type && busy.id === source.id}
							{@const title = `${source.title}「${source.name}」#${source.id}`}
							<div class="flex items-center gap-1 rounded-md py-0.5">
								{#if hidden}
									<div class="min-w-0 flex-1 px-2 text-sm wrap-anywhere">
										{source.name} <span class="text-muted-foreground text-xs">#{source.id}</span>
									</div>
								{:else}
									<button
										type="button"
										class="hover:bg-accent flex min-h-11 min-w-0 flex-1 items-center gap-2 rounded-md px-2 py-1.5 text-left text-sm sm:min-h-9"
										aria-label={`筛选${title}`}
										aria-pressed={active}
										onclick={() => choose(source)}
									>
										<span class="min-w-0 flex-1 wrap-anywhere"
											>{source.name}
											<span class="text-muted-foreground text-xs">#{source.id}</span></span
										>
										{#if active}<CheckIcon class="size-4 shrink-0" aria-hidden="true" />{/if}
									</button>
								{/if}
								<Button
									size="sm"
									variant="outline"
									class="h-11 text-xs sm:h-8"
									disabled={!!busy}
									aria-label={`${hidden ? '恢复' : '隐藏'}${title}`}
									onclick={() => onToggle(source)}
								>
									{#if hidden}<EyeIcon aria-hidden="true" />{:else}<EyeOffIcon
											aria-hidden="true"
										/>{/if}
									{changing ? '保存中…' : hidden ? '恢复' : '隐藏'}
								</Button>
							</div>
						{/each}
					</section>
				{:else}
					<p role="status" class="text-muted-foreground p-6 text-center text-sm">
						{search.trim()
							? '未找到匹配的来源'
							: hidden
								? '暂无已隐藏来源'
								: hiddenCount
									? '所有来源都已隐藏，可切到「已隐藏」恢复'
									: '暂无已配置的视频来源'}
					</p>
				{/each}
			</div>
		</Dialog.Content>
	</Dialog.Root>

	{#if selected && !selected.hidden}
		<Button
			size="icon"
			variant="ghost"
			class="min-h-11 min-w-11 sm:min-h-8 sm:min-w-8"
			disabled={!!busy}
			aria-label="隐藏此来源"
			title="隐藏此来源"
			onclick={() => selected && onToggle(selected)}
		>
			<EyeOffIcon aria-hidden="true" />
		</Button>
	{/if}
</div>
