<script lang="ts">
import { onDestroy } from "svelte";
import HistoryList from "../lib/HistoryList.svelte";
import { createHistoryRuntime } from "../lib/history/effects";

const { model, dispatch, destroy } = createHistoryRuntime();
onDestroy(destroy);
</script>

<HistoryList
	items={$model.items}
	onDelete={(id, query) => dispatch({ type: "DELETE_REQUESTED", id, query })}
/>
