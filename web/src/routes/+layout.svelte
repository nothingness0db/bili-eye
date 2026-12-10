<script lang="ts">
	import '../app.css';
	import AppSidebar from '$lib/components/app-sidebar.svelte';
	import BreadCrumb from '$lib/components/bread-crumb.svelte';
	import GlobalOperatorPrompt from '$lib/components/global-operator-prompt.svelte';
	import { Separator } from '$lib/components/ui/separator/index.js';
	import { breadcrumbStore } from '$lib/stores/breadcrumb';
	import * as Sidebar from '$lib/components/ui/sidebar/index.js';
	import { Toaster } from '$lib/components/ui/sonner/index.js';
	import { ModeWatcher } from 'mode-watcher';
	import { afterNavigate } from '$app/navigation';
	import { page } from '$app/state';
	import { onMount } from 'svelte';
	import { initializeUiTheme } from '$lib/stores/ui-theme';

	let main: HTMLDivElement;

	onMount(() => {
		initializeUiTheme();
	});

	afterNavigate(({ to }) => {
		// 页内锚点由路由处理，其余导航重置实际的滚动容器。
		if (!to?.url.hash) main?.scrollTo({ top: 0, left: 0, behavior: 'instant' });
	});
</script>

<ModeWatcher disableHeadScriptInjection />
<Toaster position="top-center" duration={3000} />
<Sidebar.Provider>
	<AppSidebar />
	<Sidebar.Inset class="flex min-w-0 flex-1 flex-col" style="height: calc(100vh - 1rem)">
		<header class="app-shell__header flex shrink-0 items-center gap-2">
			<div class="app-shell__header-inner flex items-center gap-2">
				<Sidebar.Trigger class="-ml-1" />
				<Separator orientation="vertical" class="mr-2 data-[orientation=vertical]:h-4" />
				<BreadCrumb items={$breadcrumbStore} />
			</div>
		</header>
		<div
			bind:this={main}
			class="app-shell__content min-w-0 flex-1 overflow-y-auto"
			class:app-shell__content--fixed={page.url.pathname.startsWith('/operator')}
			style="scrollbar-width: thin; scrollbar-gutter: stable !important;"
			id="main"
		>
			<slot />
		</div>
	</Sidebar.Inset>
</Sidebar.Provider>
<GlobalOperatorPrompt />
