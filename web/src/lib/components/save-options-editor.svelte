<script lang="ts">
	import AlignLeftIcon from '@lucide/svelte/icons/align-left';
	import CaptionsIcon from '@lucide/svelte/icons/captions';
	import CircleUserRoundIcon from '@lucide/svelte/icons/circle-user-round';
	import DatabaseIcon from '@lucide/svelte/icons/database';
	import FileVideoIcon from '@lucide/svelte/icons/file-video';
	import ImageIcon from '@lucide/svelte/icons/image';
	import MessageSquareIcon from '@lucide/svelte/icons/message-square';
	import TypeIcon from '@lucide/svelte/icons/type';
	import UserRoundIcon from '@lucide/svelte/icons/user-round';
	import { Label } from '$lib/components/ui/label/index.js';
	import { Switch } from '$lib/components/ui/switch/index.js';
	import type { SaveOptions } from '$lib/types';

	interface Props {
		value: SaveOptions;
		disabled?: boolean;
	}

	let { value = $bindable(), disabled = false }: Props = $props();

	const items = [
		{ key: 'videoFile', label: '视频文件', description: 'MP4 视频本体', icon: FileVideoIcon },
		{ key: 'cover', label: '封面', description: '视频封面和缩略图', icon: ImageIcon },
		{ key: 'title', label: '标题', description: 'NFO 中的标题字段', icon: TypeIcon },
		{ key: 'description', label: '简介', description: 'NFO 中的剧情简介', icon: AlignLeftIcon },
		{
			key: 'videoSnapshot',
			label: '视频数据快照',
			description: 'metadata.json',
			icon: DatabaseIcon
		},
		{
			key: 'upperAvatar',
			label: 'UP 主头像',
			description: 'folder.jpg',
			icon: CircleUserRoundIcon
		},
		{ key: 'upperInfo', label: 'UP 主信息', description: 'person.nfo', icon: UserRoundIcon },
		{ key: 'danmaku', label: '弹幕', description: 'ASS 弹幕文件', icon: MessageSquareIcon },
		{ key: 'subtitle', label: '字幕', description: 'SRT 字幕文件', icon: CaptionsIcon }
	] as const;
</script>

<div class="grid gap-2 sm:grid-cols-2 lg:grid-cols-3">
	{#each items as item (item.key)}
		<div class="bg-muted/25 flex min-w-0 items-center gap-3 rounded-md border px-3 py-2.5">
			<div
				class="bg-background flex h-8 w-8 shrink-0 items-center justify-center rounded-md border"
			>
				<item.icon class="text-muted-foreground h-4 w-4" />
			</div>
			<div class="min-w-0 flex-1">
				<Label for={`save-option-${item.key}`} class="block truncate text-sm font-medium">
					{item.label}
				</Label>
				<p class="text-muted-foreground truncate text-xs">{item.description}</p>
			</div>
			<Switch
				id={`save-option-${item.key}`}
				checked={value[item.key]}
				onCheckedChange={(checked) => (value = { ...value, [item.key]: checked })}
				{disabled}
				aria-label={`保存${item.label}`}
			/>
		</div>
	{/each}
</div>
