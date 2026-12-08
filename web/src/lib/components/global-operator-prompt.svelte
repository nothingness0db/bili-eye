<script lang="ts">
	import { goto } from '$app/navigation';
	import { currentOperatorContext } from '$lib/operator-context';
	import api from '$lib/api';
	import type { ApiError } from '$lib/types';
	import BotIcon from '@lucide/svelte/icons/bot';
	import ArrowUpIcon from '@lucide/svelte/icons/arrow-up';
	import XIcon from '@lucide/svelte/icons/x';
	import LoaderCircleIcon from '@lucide/svelte/icons/loader-circle';
	import { toast } from 'svelte-sonner';

	let open = $state(false);
	let prompt = $state('');
	let loading = $state(false);

	async function submit() {
		const content = prompt.trim();
		if (!content || loading) return;
		loading = true;
		try {
			const context = currentOperatorContext();
			const conversation = await api.createOperatorConversation({
				title: content.slice(0, 36),
				context
			});
			await api.sendOperatorMessage(conversation.data.conversation.id, { content, context });
			open = false;
			prompt = '';
			await goto(`/operator?conversation=${conversation.data.conversation.id}`);
		} catch (error) {
			toast.error('无法创建 Operator 任务', {
				description: (error as ApiError).message
			});
		} finally {
			loading = false;
		}
	}

	function handleKeydown(event: KeyboardEvent) {
		if (event.key === 'Escape') open = false;
	}
</script>

<svelte:window onkeydown={handleKeydown} />

{#if open}
	<div class="operator-quick__backdrop" role="presentation" onclick={() => (open = false)}></div>
	<dialog open class="operator-quick" aria-modal="true" aria-label="Bili Eye Operator">
		<header class="operator-quick__head">
			<span class="operator-quick__mark"><BotIcon /></span>
			<div>
				<strong>Bili Eye Operator</strong>
				<span>当前页面上下文已自动带入</span>
			</div>
			<button
				class="operator-quick__close"
				type="button"
				aria-label="关闭"
				onclick={() => (open = false)}
			>
				<XIcon />
			</button>
		</header>
		<textarea
			bind:value={prompt}
			placeholder="描述要检索、分析或维护的内容"
			rows="4"
			disabled={loading}
			onkeydown={(event) => {
				if ((event.ctrlKey || event.metaKey) && event.key === 'Enter') submit();
			}}></textarea>
		<footer class="operator-quick__foot">
			<span>{prompt.length}/2000</span>
			<button
				type="button"
				class="operator-quick__send"
				disabled={!prompt.trim() || loading}
				onclick={submit}
			>
				{#if loading}
					<LoaderCircleIcon class="spin" />
				{:else}
					<ArrowUpIcon />
				{/if}
			</button>
		</footer>
	</dialog>
{/if}

<button
	class="operator-quick__trigger"
	type="button"
	title="Bili Eye Operator"
	aria-label="打开 Bili Eye Operator"
	onclick={() => (open = true)}
>
	<BotIcon />
	<span>Operator</span>
</button>

<style>
	.operator-quick__trigger {
		position: fixed;
		right: 22px;
		bottom: 20px;
		z-index: var(--z-sticky);
		display: inline-flex;
		align-items: center;
		gap: 8px;
		height: 42px;
		padding: 0 15px 0 12px;
		border: 1px solid var(--color-ink);
		border-radius: var(--radius-pill);
		background: var(--color-primary-action);
		color: var(--color-primary-action-ink);
		box-shadow: var(--shadow-float);
		font: 600 var(--text-sm) var(--font-body);
	}

	.operator-quick__trigger :global(svg) {
		width: 18px;
		height: 18px;
	}

	.operator-quick__backdrop {
		position: fixed;
		inset: 0;
		z-index: calc(var(--z-modal) - 1);
		background: color-mix(in oklab, var(--color-ink) 34%, transparent);
		backdrop-filter: blur(3px);
	}

	.operator-quick {
		position: fixed;
		z-index: var(--z-modal);
		inset: auto 24px 72px auto;
		margin: 0;
		padding: 0;
		right: 24px;
		bottom: 72px;
		width: min(560px, calc(100vw - 32px));
		border: 1px solid var(--color-ink);
		border-radius: var(--radius-card);
		background: var(--color-plate);
		box-shadow: var(--shadow-float);
		overflow: hidden;
	}

	.operator-quick__head {
		display: grid;
		grid-template-columns: 36px minmax(0, 1fr) 32px;
		align-items: center;
		gap: 10px;
		padding: 14px 14px 12px;
		border-bottom: 1px solid var(--color-rule-2);
	}

	.operator-quick__mark {
		display: grid;
		width: 36px;
		height: 36px;
		place-items: center;
		border-radius: var(--radius-control);
		background: var(--color-accent-soft);
		color: var(--color-accent-soft-ink);
	}

	.operator-quick__mark :global(svg) {
		width: 18px;
		height: 18px;
	}

	.operator-quick__head div {
		display: grid;
		gap: 2px;
	}

	.operator-quick__head strong {
		font-size: var(--text-sm);
	}

	.operator-quick__head span {
		color: var(--color-muted);
		font-size: var(--text-xs);
	}

	.operator-quick__close {
		display: grid;
		width: 32px;
		height: 32px;
		place-items: center;
		border-radius: var(--radius-control);
	}

	.operator-quick__close:hover {
		background: var(--color-paper-2);
	}

	.operator-quick__close :global(svg) {
		width: 16px;
		height: 16px;
	}

	.operator-quick textarea {
		width: 100%;
		min-height: 126px;
		resize: none;
		border: 0;
		background: transparent;
		padding: 16px;
		color: var(--color-ink);
		font: 400 var(--text-md)/1.65 var(--font-body);
		outline: none;
	}

	.operator-quick__foot {
		display: flex;
		align-items: center;
		justify-content: space-between;
		padding: 10px 12px 12px 16px;
		border-top: 1px solid var(--color-rule-2);
		color: var(--color-muted);
		font-size: var(--text-xs);
	}

	.operator-quick__send {
		display: grid;
		width: 34px;
		height: 34px;
		place-items: center;
		border-radius: var(--radius-control);
		background: var(--color-primary-action);
		color: var(--color-primary-action-ink);
	}

	.operator-quick__send:disabled {
		opacity: 0.42;
	}

	.operator-quick__send :global(svg) {
		width: 17px;
		height: 17px;
	}

	.operator-quick__send :global(.spin) {
		animation: spin 0.8s linear infinite;
	}

	@keyframes spin {
		to {
			transform: rotate(360deg);
		}
	}

	@media (max-width: 40rem) {
		.operator-quick__trigger {
			right: 14px;
			bottom: 14px;
		}

		.operator-quick {
			inset: auto 14px 66px auto;
		}
	}
</style>
