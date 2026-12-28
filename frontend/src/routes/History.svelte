<script lang="ts">
import { onDestroy } from "svelte";
import HistoryList from "../lib/HistoryList.svelte";
import { createHistoryRuntime } from "../lib/history/effects";

const { model, dispatch, destroy } = createHistoryRuntime();
onDestroy(destroy);
</script>

<main class="history-route">
	{#if $model.error}
		<div class="route-error-banner" role="alert">{$model.error}</div>
	{/if}
	<HistoryList
		items={$model.items}
		isLoading={$model.isLoading}
		onDelete={(id, query) => dispatch({ type: "DELETE_REQUESTED", id, query })}
	/>
</main>

<style>
.history-route {
	flex: 1;
	min-height: 0;
	display: flex;
	flex-direction: column;
	overflow: hidden;
	background: var(--surface-canvas);
}

.route-error-banner {
	margin: 0.75rem 1rem 0;
	padding: 0.65rem 0.9rem;
	border-radius: 8px;
	background: #fef2f2;
	border: 1px solid #fecaca;
	color: #991b1b;
	font-size: 0.9rem;
	flex-shrink: 0;
}
</style>
