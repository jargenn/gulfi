<script lang="ts">
import Empty from "./Empty.svelte";
import { buildHistorySearchUrl } from "./history/state";
import type { History } from "./types";
import { getBgColor } from "./utils";

let {
	items,
	onDelete,
}: {
	items: History[];
	onDelete: (id: number, query: string) => void;
} = $props();

const strategyLabels = {
	Fts: "Full Text Search",
	Semantic: "Búsqueda semántica",
	ReciprocalRankFusion: "ReciprocalRankFusion",
};
</script>

<div>
    {#if items.length > 0}
        <div class="list-header">
            <h2 class="list-title">Historial de búsquedas</h2>
        </div>
    {/if}

    <div class="history-card-container">
        {#if items.length > 0}
            {#each items as item (item.id)}
                <div class="history-card">
                    <div class="card-header">
                        <div>
                            <h3 class="query">{item.query}</h3>
                            <div>
                                <span
                                    class="strategy-tag {getBgColor(
                                        item.strategy,
                                    )}"
                                >
                                    {strategyLabels[item.strategy]}
                                </span>
                                <span class="timestamp">{item.fecha}</span>
                            </div>
                        </div>
                    </div>

                    <div class="details-grid">
                        {#if item.filters}
                            <div class="detail-item">
                                <span class="detail-label">Filtros</span>
                                <span class="detail-value">{item.filters}</span>
                            </div>
                        {/if}

                        <div class="detail-item">
                            <span class="detail-label">Nº Vecinos</span>
                            <span class="detail-value">{item.neighbors}</span>
                        </div>

                        <div class="detail-item">
                            <span class="detail-label">Pesos de búsqueda</span>
                            <div class="weights">
                                {#if item.peso_fts + item.peso_semantic > 0}
                                    <p class="weight">
                                        FTS: {Math.round(
                                            (item.peso_fts /
                                                (item.peso_fts + item.peso_semantic)) *
                                                100,
                                        )}%
                                    </p>
                                    <p class="weight">
                                        Semántica: {Math.round(
                                            (item.peso_semantic /
                                                (item.peso_fts + item.peso_semantic)) *
                                                100,
                                        )}%
                                    </p>
                                {:else}
                                    <p class="weight">FTS: 100%</p>
                                {/if}
                            </div>
                        </div>
                    </div>

                    <div class="card-footer">
                        <button
                            type="button"
                            onclick={() => onDelete(item.id, item.query)}
                            class="btn delete-button"
                            >Borrar
                        </button>
                        <a
                            href={buildHistorySearchUrl(item)}
                            class="btn search-button">Buscar</a
                        >
                    </div>
                </div>
            {/each}
        {:else}
            <Empty
                titulo="Tienes el historial vacío"
                motivo="Parece que todavía no realizaste ninguna búsqueda."
                solucion="Empezá explorando y realizá una búsqueda."
            />
        {/if}
    </div>
</div>
