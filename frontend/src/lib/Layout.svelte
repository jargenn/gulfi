<script lang="ts">
import {
	activeDocumentStore,
	catalogModel,
	selectDocument,
} from "./catalog/effects";
import { indexModeLabel } from "./catalog/state";
</script>

<header class="top-bar">
	<a href="/" class="brand">gulfi</a>

	<div class="catalog-bar">
		{#if $catalogModel.isLoading && $catalogModel.documents.length === 0}
			<span class="catalog-muted">Cargando datasets...</span>
		{:else if $catalogModel.documents.length === 0}
			<span class="catalog-muted">Sin datasets cargados</span>
			<a href="/ingest" class="top-bar-cta">+ Cargar dataset</a>
		{:else}
			<label class="doc-picker" for="active-dataset-select">
				<span>Dataset:</span>
				<select
					id="active-dataset-select"
					value={$catalogModel.activeName ?? ""}
					onchange={(e) =>
						selectDocument((e.currentTarget as HTMLSelectElement).value || null)}
				>
					{#each $catalogModel.documents as doc (doc.name)}
						<option value={doc.name}>
							{doc.name} ({doc.row_count} {doc.row_count === 1 ? "fila" : "filas"})
						</option>
					{/each}
				</select>
			</label>

			{#if $activeDocumentStore}
				<span class="index-pill" class:hybrid={$activeDocumentStore.vec_count > 0}>
					{indexModeLabel($activeDocumentStore)}
				</span>
			{/if}
		{/if}
	</div>
</header>

<!-- svelte-ignore slot_element_deprecated -->
<div class="content-wrapper">
	<slot />
</div>

<style>
.top-bar {
	display: flex;
	align-items: center;
	justify-content: space-between;
	gap: 1rem;
	padding: 0.65rem 1.25rem;
	background: var(--my-dark-gray);
	color: white;
	border-bottom: 1px solid #303836;
}

.brand {
	color: white;
	text-decoration: none;
	font-weight: 700;
	letter-spacing: 0.04em;
	font-size: 1.05rem;
}

.catalog-bar {
	display: flex;
	align-items: center;
	gap: 0.75rem;
	flex-wrap: wrap;
}

.catalog-muted {
	color: #b7bec4;
	font-size: 0.85rem;
}

.doc-picker {
	display: flex;
	align-items: center;
	gap: 0.5rem;
	margin: 0;
	font-size: 0.85rem;
	font-weight: 500;
	color: #dce1e5;
}

.doc-picker select {
	width: auto;
	min-width: 13rem;
	padding: 0.35rem 0.6rem;
	background: #2b3330;
	color: white;
	border: 1px solid #495450;
	border-radius: 6px;
	font-size: 0.85rem;
}

.index-pill {
	font-size: 0.75rem;
	font-weight: 600;
	padding: 0.2rem 0.55rem;
	border-radius: 999px;
	background: #36413e;
	color: #dce1e5;
}

.index-pill.hybrid {
	background: #26543a;
	color: #d8f5e3;
}

.top-bar-cta {
	display: inline-flex;
	align-items: center;
	padding: 0.35rem 0.75rem;
	background: var(--my-green);
	color: #102016;
	font-weight: 600;
	font-size: 0.82rem;
	border-radius: 6px;
	text-decoration: none;
	transition: background-color 0.16s ease;
}

.top-bar-cta:hover {
	background: #92caa8;
}
</style>
