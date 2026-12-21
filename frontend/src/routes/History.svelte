<script lang="ts">
import { onDestroy } from "svelte";
import HistoryList from "../lib/HistoryList.svelte";
import { createHistoryRuntime } from "../lib/history/effects";

const { model, dispatch, destroy } = createHistoryRuntime();
onDestroy(destroy);
</script>

<main class="history-route">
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
</style>
