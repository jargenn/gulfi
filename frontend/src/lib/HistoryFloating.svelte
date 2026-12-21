<script lang="ts">
import { onDestroy } from "svelte";
import { createFloatingHistoryRuntime } from "./history/effects";

let {
	onSelectQuery,
}: {
	onSelectQuery?: (query: string) => void;
} = $props();

const { model, dispatch, destroy } = createFloatingHistoryRuntime(
	() => onSelectQuery,
);
onDestroy(destroy);
</script>

{#if $model.visible}
    <div
        class="history-overlay"
        role="button"
        tabindex="0"
        onclick={() => dispatch({ type: "CLOSE" })}
        onkeydown={(e) => e.key === "Enter" && dispatch({ type: "CLOSE" })}
        aria-label="Close overlay"
    >
        <div
            class="history-window"
            role="presentation"
            onclick={(e) => e.stopPropagation()}
        >
            <div class="history-header">
                <h2 class="history-title">Historial de búsquedas</h2>
            </div>
            <div class="history-body">
                {#if $model.items.length > 0}
                    <ul class="history-list">
                        {#each $model.items as item (item.id)}
                            <li class="history-item">
                                <button
                                    type="button"
                                    class="query-text query-text-btn"
                                    onclick={() =>
                                        dispatch({
                                            type: "SELECT_QUERY",
                                            query: item.query,
                                        })}
                                >
                                    {item.query}
                                </button>
                                <button
                                    type="button"
                                    aria-label="borrar elemento"
                                    class="delete-btn"
                                    onclick={(e) => {
                                        e.stopPropagation();
                                        dispatch({
                                            type: "DELETE_REQUESTED",
                                            id: item.id,
                                            query: item.query,
                                        });
                                    }}
                                    title="Eliminar del historial"
                                >
                                    <svg
                                        width="20"
                                        height="20"
                                        viewBox="0 0 24 24"
                                        fill="none"
                                        stroke="currentColor"
                                        stroke-width="2"
                                        stroke-linecap="round"
                                        stroke-linejoin="round"
                                        ><polyline points="3 6 5 6 21 6"
                                        ></polyline><path
                                            d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6m3 0V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"
                                        ></path></svg
                                    >
                                </button>
                            </li>
                        {/each}
                    </ul>
                {:else}
                    <div class="empty-history">
                        No hay búsquedas en el historial
                    </div>
                {/if}
            </div>
        </div>
    </div>
{/if}

<style>
.query-text-btn {
	background: none;
	border: none;
	text-align: left;
	font: inherit;
	color: inherit;
	cursor: pointer;
	padding: 0;
}
</style>
