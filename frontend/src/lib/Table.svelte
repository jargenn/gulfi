<script lang="ts">
import { cellKey, cellPreviewText, isCellLong } from "./search/state";

let {
	columns,
	rows,
	statusMessage,
	isStreaming,
	streamingCount,
	page,
	totalPages,
	rowOffset,
	expandedCells,
	selectedHeader,
	onPageChange,
	onSelectColumn,
	onToggleCell,
	onInspectRow,
}: {
	columns: string[];
	rows: string[][];
	statusMessage: string;
	isStreaming: boolean;
	streamingCount: number;
	page: number;
	totalPages: number;
	rowOffset: number;
	expandedCells: string[];
	selectedHeader: string | null;
	onPageChange: (page: number) => void;
	onSelectColumn: (columnIndex: number) => void;
	onToggleCell: (key: string) => void;
	onInspectRow: (rowIndex: number) => void;
} = $props();
</script>

{#if isStreaming && rows.length === 0}
    <div class="skeleton-table" aria-busy="true" aria-label="Cargando resultados">
        <div class="skeleton-header">Buscando resultados...</div>
        {#each [0, 1, 2, 3, 4] as idx (idx)}
            <div class="skeleton-row">
                <div class="skeleton-bar short"></div>
                <div class="skeleton-bar medium"></div>
                <div class="skeleton-bar long"></div>
            </div>
        {/each}
    </div>
{:else if isStreaming}
    <div class="stream-pill">
        Recibiendo resultados ({streamingCount})...
    </div>
{/if}

{#if columns.length > 0}
    <div class="tooltip">
        Haz click en las columnas que quieras exportar a CSV, se acumularan
        hasta que presiones descargar!
    </div>
    <div class="table-header">
        <div class="result-count">{statusMessage}</div>
        <div class="pagination">
            <button
                type="button"
                disabled={page <= 0}
                onclick={() => onPageChange(0)}
            >
                &laquo;
            </button>
            <button
                type="button"
                disabled={page <= 0}
                onclick={() => onPageChange(page - 1)}
            >
                &lsaquo;
            </button>
            <span class="page-info">Página {page + 1} de {totalPages}</span>
            <button
                type="button"
                disabled={page >= totalPages - 1}
                onclick={() => onPageChange(page + 1)}
            >
                &rsaquo;
            </button>
            <button
                type="button"
                disabled={page >= totalPages - 1}
                onclick={() => onPageChange(totalPages - 1)}
            >
                &raquo;
            </button>
        </div>
    </div>
    <table class="modern-table" id="table-content">
        <thead>
            <tr>
                <th scope="col" class="inspect-col">Detalle</th>
                {#each columns as column, index (column)}
                    <th
                        scope="col"
                        class:selected-col={selectedHeader === column}
                        onclick={() => onSelectColumn(index)}
                    >
                        {column}
                    </th>
                {/each}
            </tr>
        </thead>
        <tbody>
            {#each rows as row, rowIdx (rowOffset + rowIdx)}
                <tr>
                    <td class="inspect-cell">
                        <button
                            type="button"
                            class="inspect-btn"
                            title="Ver fila completa"
                            onclick={() => onInspectRow(rowOffset + rowIdx)}
                        >
                            Ver
                        </button>
                    </td>
                    {#each row as cell, cellIdx (cellIdx)}
                        {@const key = cellKey(rowOffset + rowIdx, cellIdx)}
                        {@const longCell = Boolean(cell) && isCellLong(cell)}
                        {@const expanded = expandedCells.includes(key)}
                        <td>
                            {#if !cell}
                                &nbsp;
                            {:else if longCell && !expanded}
                                <span class="cell-collapsed">{cellPreviewText(cell)}</span>
                                <button
                                    type="button"
                                    class="cell-toggle"
                                    onclick={() => onToggleCell(key)}
                                >
                                    Ver más
                                </button>
                            {:else if longCell}
                                <div class="cell-expanded">{@html cell}</div>
                                <button
                                    type="button"
                                    class="cell-toggle"
                                    onclick={() => onToggleCell(key)}
                                >
                                    Ver menos
                                </button>
                            {:else}
                                {@html cell}
                            {/if}
                        </td>
                    {/each}
                </tr>
            {/each}
        </tbody>
    </table>
{/if}

<style>
    .modern-table {
        width: 98.5%;
        margin: 2rem;
        background: white;
        border-collapse: collapse;
        background-color: white;
        font-size: 1.1rem;
        overflow: hidden;

        border-radius: var(--my-border-radius);
        border: 1px solid var(--my-light-gray);
        box-shadow: var(--my-popup-shadow);
    }

    .modern-table thead {
        background-color: rgba(0, 0, 0, 0.05);
    }

    .modern-table th {
        text-align: left;
        padding: 12px;
        font-size: 16px;
        background: var(--my-light-gray);
        font-weight: 600;
        text-transform: uppercase;
        letter-spacing: 0.5px;
        cursor: pointer;
    }

    .modern-table th:hover {
        background-color: #f9fafb;
        color: var(--my-green);
    }

    .modern-table th.selected-col {
        color: var(--my-dark-green);
        background-color: #e2efe7;
    }

    .modern-table th:active {
        background-color: #93c5fd;
    }

    .modern-table td {
        padding: 12px;
        border-top: 1px solid rgba(0, 0, 0, 0.05);
        vertical-align: top;
    }

    .cell-collapsed,
    .cell-expanded {
        word-break: break-word;
    }

    .cell-toggle {
        display: inline-block;
        margin-left: 0.4rem;
        margin-top: 0.2rem;
        padding: 0.1rem 0.45rem;
        font-size: 0.78rem;
        font-weight: 600;
        color: var(--my-dark-green);
        background: #e2efe7;
        border: 1px solid var(--my-green);
        border-radius: 4px;
        cursor: pointer;
    }

    .cell-toggle:hover {
        background: var(--my-green);
        color: white;
    }

    .inspect-col {
        width: 4.5rem;
        cursor: default;
    }

    .inspect-cell {
        white-space: nowrap;
    }

    .inspect-btn {
        padding: 0.2rem 0.5rem;
        font-size: 0.78rem;
        font-weight: 600;
        color: var(--my-dark-gray);
        background: var(--my-light-gray);
        border: 1px solid #d5d9df;
        border-radius: 4px;
        cursor: pointer;
    }

    .inspect-btn:hover {
        border-color: var(--my-dark-green);
        color: var(--my-dark-green);
    }

    .modern-table tr:hover {
        background-color: rgba(0, 0, 0, 0.02);
    }

    .skeleton-table {
        margin: 1.5rem 2rem;
        background: white;
        border: 1px solid #e2e6eb;
        border-radius: var(--my-border-radius);
        padding: 1rem 1.25rem;
        box-shadow: var(--my-shadow);
    }

    .skeleton-header {
        font-size: 0.88rem;
        font-weight: 600;
        color: var(--my-mid-gray);
        margin-bottom: 0.9rem;
    }

    .skeleton-row {
        display: grid;
        grid-template-columns: 1fr 2fr 3fr;
        gap: 1rem;
        padding: 0.7rem 0;
        border-top: 1px solid #eef0f3;
    }

    .skeleton-bar {
        height: 12px;
        border-radius: 6px;
        background: linear-gradient(90deg, #eceff3 25%, #f6f8fa 50%, #eceff3 75%);
        background-size: 200% 100%;
        animation: shimmer 1.1s linear infinite;
    }

    .skeleton-bar.short {
        width: 70%;
    }

    .skeleton-bar.medium {
        width: 85%;
    }

    .skeleton-bar.long {
        width: 95%;
    }

    .stream-pill {
        display: inline-flex;
        align-items: center;
        margin: 0.75rem 2rem 0;
        padding: 0.35rem 0.75rem;
        border-radius: 999px;
        background: #e2efe7;
        color: var(--my-dark-green);
        font-size: 0.82rem;
        font-weight: 600;
    }

    @keyframes shimmer {
        0% {
            background-position: 200% 0;
        }
        100% {
            background-position: -200% 0;
        }
    }
</style>
