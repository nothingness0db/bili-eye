<script lang="ts">
	import { onDestroy, onMount } from 'svelte';
	import api from '$lib/api';

	export let sourceId: number;
	export let dynamicId: string;
	export let name: string;
	export let alt = '';
	export let className = '';

	let src = '';
	let objectUrl = '';
	let controller: AbortController | undefined;

	let failed = false;
	onMount(load);
	function load() {
		controller?.abort();
		if (objectUrl) URL.revokeObjectURL(objectUrl);
		src = objectUrl = '';
		failed = false;
		const request = new AbortController();
		controller = request;
		const token = api.getAuthToken();
		const headers: HeadersInit = token ? { Authorization: token } : {};
		const params = new URLSearchParams({ name });

		fetch(`/api/dynamic-sources/${sourceId}/dynamics/${dynamicId}/file?${params}`, {
			headers,
			signal: request.signal
		})
			.then((response) => {
				if (!response.ok) throw new Error(`图片加载失败: ${response.status}`);
				return response.blob();
			})
			.then((blob) => {
				if (request.signal.aborted) return;
				objectUrl = URL.createObjectURL(blob);
				src = objectUrl;
			})
			.catch(() => {
				if (!request.signal.aborted) failed = true;
			});
	}

	onDestroy(() => {
		controller?.abort();
		if (objectUrl) URL.revokeObjectURL(objectUrl);
	});
</script>

{#if failed}
	<button type="button" class="rounded border p-3 text-xs" onclick={load}
		>{alt} 加载失败 · 重试</button
	>
{:else if src}
	<img {src} {alt} class={className} onerror={() => (failed = true)} />
{:else}
	<span class="text-muted-foreground text-xs">正在加载{alt}…</span>
{/if}
