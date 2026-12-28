<script lang="ts">
import { onDestroy } from "svelte";
import {
	catalogModel,
	deleteDocument,
	selectDocument,
} from "../lib/catalog/effects";
import { formatBytes, indexModeLabel } from "../lib/catalog/state";
import { translateRawDetail } from "../lib/errors/es";
import { createIngestRuntime } from "../lib/ingest/effects";
import {
	extractDroppedFiles,
	filterSupportedFiles,
} from "../lib/ingest/files";
import {
	canSubmit,
	type IngestStrategy,
	progressStageLabel,
	SUPPORTED_EXTENSIONS,
	visibleColumns,
} from "../lib/ingest/state";

const { model, dispatch, destroy } = createIngestRuntime();
onDestroy(destroy);

let fileInput: HTMLInputElement | undefined = $state();
let folderInput: HTMLInputElement | undefined = $state();
let confirmingDeleteName = $state<string | null>(null);
const submitEnabled = $derived(canSubmit($model));

async function onDrop(event: DragEvent) {
	event.preventDefault();
	dispatch({ type: "DRAG_LEAVE" });
	if (!event.dataTransfer) return;
	const extracted = await extractDroppedFiles(event.dataTransfer);
	dispatch({
		type: "FILES_SELECTED",
		files: extracted.files,
		skipped: extracted.skipped,
		folderName: extracted.folderName,
	});
}

function onDragOver(event: DragEvent) {
	event.preventDefault();
	dispatch({ type: "DRAG_ENTER" });
}

function onFileInputChange(event: Event) {
	const input = event.currentTarget as HTMLInputElement;
	if (input.files?.length) {
		const extracted = filterSupportedFiles(input.files);
		dispatch({
			type: "FILES_SELECTED",
			files: extracted.files,
			skipped: extracted.skipped,
			folderName: extracted.folderName,
		});
		input.value = "";
	}
}
</script>

<main class="ingest-page">
	<header class="ingest-header">
		<h1>Cargar dataset</h1>
		<p class="subtitle">
			Arrastrá archivos CSV, TSV, JSON o JSONL para inspeccionar columnas y elegir qué indexar.
		</p>
	</header>

	{#if $model.step === "drop"}
		<section
			class="drop-zone"
			class:dragging={$model.isDragging}
			role="button"
			tabindex="0"
			ondragover={onDragOver}
			ondragleave={() => dispatch({ type: "DRAG_LEAVE" })}
			ondrop={onDrop}
			onclick={() => fileInput?.click()}
			onkeydown={(e) => {
				if (e.key === "Enter" || e.key === " ") {
					e.preventDefault();
					fileInput?.click();
				}
			}}
		>
			<input
				bind:this={fileInput}
				class="hidden"
				type="file"
				multiple
				accept={SUPPORTED_EXTENSIONS.join(",")}
				onchange={onFileInputChange}
			/>
			<input
				bind:this={folderInput}
				class="hidden"
				type="file"
				multiple
				webkitdirectory
				onchange={onFileInputChange}
			/>
			<div class="drop-icon" aria-hidden="true">
				<svg
					xmlns="http://www.w3.org/2000/svg"
					width="40"
					height="40"
					viewBox="0 0 24 24"
					fill="none"
					stroke="currentColor"
					stroke-width="2"
					stroke-linecap="round"
					stroke-linejoin="round"
				>
					<path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4" />
					<polyline points="17 8 12 3 7 8" />
					<line x1="12" x2="12" y1="3" y2="15" />
				</svg>
			</div>
			<h2>Arrastrá archivos o una carpeta aquí</h2>
			<p class="hint">
				Formatos soportados: {SUPPORTED_EXTENSIONS.join(", ")} (uno o varios archivos combinados en un solo dataset)
			</p>
			<div class="drop-actions">
				<button
					type="button"
					class="btn search-button"
					onclick={(e) => {
						e.stopPropagation();
						fileInput?.click();
					}}
				>
					Elegir archivos
				</button>
			</div>
		</section>

		{#if $model.error}
			<div class="banner banner-error" role="alert">{$model.error}</div>
		{/if}

		{#if $catalogModel.documents.length > 0}
			<section class="panel existing-datasets">
				<div class="panel-top">
					<div>
						<h2>Datasets cargados</h2>
						<p class="muted">
							{$catalogModel.documents.length}
							{$catalogModel.documents.length === 1 ? "dataset disponible" : "datasets disponibles"}
						</p>
					</div>
				</div>

				{#if $catalogModel.error}
					<div class="banner banner-error" role="alert">{$catalogModel.error}</div>
				{/if}

				<ul class="dataset-list">
					{#each $catalogModel.documents as doc (doc.name)}
						<li class="dataset-row">
							<div class="dataset-meta">
								<strong>{doc.name}</strong>
								<span class="muted">
									{doc.row_count} {doc.row_count === 1 ? "fila" : "filas"} &middot;
									{doc.fields.length} {doc.fields.length === 1 ? "columna" : "columnas"} &middot;
									{formatBytes(doc.size_bytes)}
								</span>
								<span class="pill" class:pill-embed={doc.vec_count > 0} class:pill-unique={doc.vec_count === 0}>
									{indexModeLabel(doc)}
								</span>
								{#if doc.vec_count > 0}
									<span class="pill pill-model" title="Modelo de embeddings usado">
										{doc.embedding_model}
									</span>
								{/if}
							</div>
							<div class="dataset-actions">
								<a
									href="/"
									class="btn btn-secondary link-btn"
									onclick={() => selectDocument(doc.name)}
								>
									Buscar
								</a>
								{#if confirmingDeleteName === doc.name}
									<button
										type="button"
										class="btn delete-button"
										disabled={$catalogModel.deletingName === doc.name}
										onclick={() => {
											confirmingDeleteName = null;
											deleteDocument(doc.name);
										}}
									>
										¿Confirmar?
									</button>
									<button
										type="button"
										class="btn btn-secondary"
										onclick={() => (confirmingDeleteName = null)}
									>
										Cancelar
									</button>
								{:else}
									<button
										type="button"
										class="btn delete-button"
										disabled={$catalogModel.deletingName === doc.name}
										onclick={() => (confirmingDeleteName = doc.name)}
									>
										{$catalogModel.deletingName === doc.name ? "Eliminando..." : "Eliminar"}
									</button>
								{/if}
							</div>
						</li>
					{/each}
				</ul>
			</section>
		{/if}
	{:else if $model.step === "previewing"}
		<section class="panel status-panel">
			<h2>Inspeccionando esquema...</h2>
			<p class="muted">
				Analizando {$model.fileNames.length}
				{$model.fileNames.length === 1 ? "archivo" : "archivos"}:
				{$model.fileNames.join(", ")}
			</p>
			<div class="progress-track">
				<div class="progress-bar indeterminate"></div>
			</div>
		</section>
	{:else if $model.step === "configure"}
		<section class="panel">
			<div class="panel-top">
				<div>
					<h2>Configurar dataset</h2>
					<p class="muted">
						{$model.preview.files}
						{$model.preview.files === 1 ? "archivo" : "archivos"}
						({$model.fileNames.join(", ")}) &middot; muestra de {$model.preview.profile.sampled_rows}
						{$model.preview.profile.sampled_rows === 1 ? "fila" : "filas"}
					</p>
				</div>
				<button
					type="button"
					class="btn btn-secondary"
					onclick={() => dispatch({ type: "RESET" })}
				>
					Cambiar archivos
				</button>
			</div>

			{#if $model.error}
				<div class="banner banner-error" role="alert">{$model.error}</div>
			{/if}

			{#if $model.skippedFiles > 0}
				<div class="banner banner-info">
					Se ignoraron {$model.skippedFiles}
					{$model.skippedFiles === 1 ? "archivo no soportado" : "archivos no soportados"}.
				</div>
			{/if}

			{#if $model.preview.schemas_differ}
				<div class="banner banner-info">
					Los archivos tienen columnas distintas. Elegí qué columnas incluir y embeber por archivo; las filas que no tengan una columna quedarán vacías.
				</div>
				<div class="file-tabs" role="tablist" aria-label="Archivos del lote">
					{#each $model.preview.file_profiles as fp (fp.filename)}
						<button
							type="button"
							role="tab"
							aria-selected={$model.activeFileTab === fp.filename}
							class="file-tab"
							class:active-tab={$model.activeFileTab === fp.filename}
							onclick={() => dispatch({ type: "SET_FILE_TAB", tab: fp.filename })}
						>
							{fp.filename}
							<span class="tab-count">{fp.columns.length}</span>
						</button>
					{/each}
					<button
						type="button"
						role="tab"
						aria-selected={$model.activeFileTab === "all"}
						class="file-tab"
						class:active-tab={$model.activeFileTab === "all"}
						onclick={() => dispatch({ type: "SET_FILE_TAB", tab: "all" })}
					>
						Todas (unión)
						<span class="tab-count">{$model.preview.profile.columns.length}</span>
					</button>
				</div>
			{/if}

			<div class="controls-grid">
				<div class="field">
					<label for="dataset-name">Nombre del dataset</label>
					<input
						id="dataset-name"
						type="text"
						value={$model.datasetName}
						oninput={(e) =>
							dispatch({
								type: "SET_NAME",
								name: (e.currentTarget as HTMLInputElement).value,
							})}
						placeholder="mi_dataset"
					/>
				</div>

				<div class="field">
					<label for="ingest-strategy">Estrategia de indexación</label>
					<select
						id="ingest-strategy"
						value={$model.strategy}
						onchange={(e) =>
							dispatch({
								type: "SET_STRATEGY",
								strategy: (e.currentTarget as HTMLSelectElement)
									.value as IngestStrategy,
							})}
					>
						<option value="fts">Solo FTS (rápido, local)</option>
						<option value="all">FTS + Vectores (híbrido)</option>
					</select>
				</div>

				<div class="field checkbox-field">
					<label class="inline-checkbox">
						<input
							type="checkbox"
							checked={$model.force}
							onchange={() => dispatch({ type: "TOGGLE_FORCE" })}
						/>
						<span>Sobrescribir si el dataset existe</span>
					</label>
				</div>
			</div>

			<div class="table-wrap">
				<table class="schema-table">
					<thead>
						<tr>
							<th class="col-check">Incluir</th>
							<th class="col-check">Embeber</th>
							<th class="col-check">Única</th>
							<th>Columna</th>
							<th>Tipo</th>
							<th>Ejemplos</th>
						</tr>
					</thead>
					<tbody>
						{#each visibleColumns($model) as col (col.name)}
							<tr class:row-excluded={!$model.includeCols.includes(col.name)}>
								<td class="col-check">
									<input
										type="checkbox"
										aria-label={`Incluir ${col.name}`}
										checked={$model.includeCols.includes(col.name)}
										onchange={() =>
											dispatch({ type: "TOGGLE_INCLUDE_COL", col: col.name })}
									/>
								</td>
								<td class="col-check">
									<input
										type="checkbox"
										aria-label={`Embeber ${col.name}`}
										checked={$model.embedCols.includes(col.name)}
										onchange={() =>
											dispatch({ type: "TOGGLE_EMBED_COL", col: col.name })}
									/>
								</td>
								<td class="col-check">
									<input
										type="checkbox"
										aria-label={`Única ${col.name}`}
										checked={$model.uniqueCols.includes(col.name)}
										onchange={() =>
											dispatch({ type: "TOGGLE_UNIQUE_COL", col: col.name })}
									/>
								</td>
								<td>
									<div class="col-name-cell">
										<code>{col.name}</code>
										{#if col.suggested_embed}
											<span class="pill pill-embed">sugerida</span>
										{/if}
										{#if col.suggested_unique}
											<span class="pill pill-unique">id</span>
										{/if}
									</div>
									{#if col.raw_name !== col.name}
										<div class="raw-name">desde "{col.raw_name}"</div>
									{/if}
								</td>
								<td>
									<span class="type-badge type-{col.col_type}">{col.col_type}</span>
								</td>
								<td class="samples-cell">
									{#if col.samples.length === 0}
										<span class="muted">—</span>
									{:else}
										{#each col.samples as sample, idx (idx)}
											<span class="sample-chip">{sample}</span>
										{/each}
									{/if}
								</td>
							</tr>
						{/each}
					</tbody>
				</table>
			</div>

			<div class="panel-footer">
				<div class="selection-summary">
					{#if $model.embedCols.length === 0}
						<span class="warn-text">Elegí al menos una columna para embeber.</span>
					{:else}
						<span class="muted">
							Columnas seleccionadas ({$model.embedCols.length}):
							<strong>{$model.embedCols.join(", ")}</strong>
						</span>
					{/if}
				</div>
				<button
					type="button"
					class="btn search-button"
					disabled={!submitEnabled}
					onclick={() => dispatch({ type: "SUBMIT_REQUESTED" })}
				>
					Cargar dataset
				</button>
			</div>
		</section>
	{:else if $model.step === "submitting"}
		<section class="panel status-panel">
			<h2>Cargando "{$model.datasetName}"...</h2>
			<p class="muted">
				{progressStageLabel($model.progress, $model.files.length)}
			</p>
			<div
				class="progress-track"
				role="progressbar"
				aria-valuenow={$model.progress.percent}
				aria-valuemin={0}
				aria-valuemax={100}
			>
				<div
					class="progress-bar"
					style={`width: ${$model.progress.percent}%`}
				></div>
			</div>
			<p class="muted progress-caption">{$model.progress.percent}%</p>

			<div class="live-metrics">
				<span>
					Archivos: <strong>{$model.progress.filesDone}/{$model.files.length}</strong>
				</span>
				{#if $model.progress.rowsLoaded > 0}
					<span>
						Filas leídas: <strong>{$model.progress.rowsLoaded}</strong>
					</span>
				{/if}
				{#if $model.progress.vecTotalChunks > 0}
					<span>
						Embeddings:
						<strong>
							{$model.progress.vecCompletedChunks}/{$model.progress.vecTotalChunks}
							lotes
						</strong>
						({$model.progress.vecTotalRows} filas)
					</span>
				{/if}
			</div>

			{#if $model.progress.rateLimitNotice}
				<div class="banner banner-info">{$model.progress.rateLimitNotice}</div>
			{/if}
		</section>
	{:else if $model.step === "done"}
		{@const failedChunks = $model.report.vec_stats?.failed_chunks ?? 0}
		<section class="panel done-panel">
			<div class="done-badge" class:done-badge-warn={failedChunks > 0}>
				{failedChunks > 0 ? "Carga completa con advertencias" : "Carga completa"}
			</div>
			<h2>{$model.datasetName}</h2>

			{#if failedChunks > 0}
				<div class="banner banner-warn" role="status">
					El dataset se creó correctamente y ya podés buscar en él, pero fallaron
					<strong>{failedChunks}</strong>
					{failedChunks === 1 ? "lote" : "lotes"} de embeddings.
					{#if $model.report.vec_stats?.errors?.[0]}
						<span class="warn-detail">
							({translateRawDetail($model.report.vec_stats.errors[0], "ingest_dataset")})
						</span>
					{/if}
				</div>
			{/if}

			<dl class="stats-grid">
				<div class="stat-card">
					<dt>Archivos</dt>
					<dd>{$model.report.files_processed}</dd>
				</div>
				<div class="stat-card">
					<dt>Filas insertadas</dt>
					<dd>{$model.report.rows_inserted}</dd>
				</div>
				<div class="stat-card">
					<dt>Índice FTS</dt>
					<dd>{$model.report.fts_synced ?? "—"}</dd>
				</div>
				<div class="stat-card">
					<dt>Vectores</dt>
					<dd>{$model.report.vec_stats?.total_inserted ?? "—"}</dd>
				</div>
				<div class="stat-card">
					<dt>Tiempo</dt>
					<dd>{$model.report.elapsed_ms} ms</dd>
				</div>
			</dl>

			<div class="done-actions">
				<a href="/" class="btn search-button link-btn">Buscar en el dataset</a>
				<button
					type="button"
					class="btn btn-secondary"
					onclick={() => dispatch({ type: "RESET" })}
				>
					Cargar otro
				</button>
			</div>
		</section>
	{/if}
</main>

<style>
.ingest-page {
	flex: 1;
	min-height: 0;
	overflow-y: auto;
	padding: 1.5rem 2rem 2.5rem;
	width: 100%;
}

.ingest-page > * {
	max-width: 68rem;
	margin-left: auto;
	margin-right: auto;
}

.ingest-header {
	margin-bottom: 1.5rem;
}

.ingest-header h1 {
	font-size: 1.75rem;
	color: var(--my-dark-gray);
	margin-bottom: 0.35rem;
}

.subtitle,
.muted {
	color: var(--my-mid-gray);
	font-size: 0.9rem;
}

.drop-zone {
	border: 2px dashed #c4cbd4;
	border-radius: var(--my-border-radius);
	background: white;
	padding: 3.25rem 2rem;
	text-align: center;
	cursor: pointer;
	transition: border-color 160ms ease, background-color 160ms ease;
}

.drop-zone:hover,
.drop-zone.dragging {
	border-color: var(--my-dark-green);
	background: #e2efe7;
}

.drop-icon {
	color: var(--my-dark-green);
	margin-bottom: 0.75rem;
}

.drop-zone h2 {
	font-size: 1.15rem;
	margin-bottom: 0.4rem;
	color: var(--my-dark-gray);
}

.hint {
	font-size: 0.85rem;
	color: var(--my-mid-gray);
}

.drop-actions {
	margin-top: 1.25rem;
	display: flex;
	justify-content: center;
	gap: 0.65rem;
	flex-wrap: wrap;
}

.banner-info {
	background: #eef5fc;
	border: 1px solid #c6dcf5;
	color: #1c4e80;
}

.file-tabs {
	display: flex;
	gap: 0.4rem;
	flex-wrap: wrap;
	margin-bottom: 1rem;
}

.file-tab {
	display: inline-flex;
	align-items: center;
	gap: 0.4rem;
	padding: 0.4rem 0.75rem;
	font-size: 0.82rem;
	font-weight: 600;
	color: var(--my-dark-gray);
	background: var(--my-light-gray);
	border: 1px solid #d5dbe2;
	border-radius: 6px;
	cursor: pointer;
}

.file-tab.active-tab {
	background: #e2efe7;
	border-color: var(--my-green);
	color: var(--my-dark-green);
}

.tab-count {
	font-size: 0.72rem;
	padding: 0.05rem 0.35rem;
	border-radius: 999px;
	background: rgba(0, 0, 0, 0.08);
}

.row-excluded {
	opacity: 0.5;
}

.panel {
	background: white;
	border: 1px solid #dfe3e8;
	border-radius: var(--my-border-radius);
	box-shadow: var(--my-shadow);
	padding: 1.5rem;
}

.panel-top {
	display: flex;
	justify-content: space-between;
	align-items: flex-start;
	gap: 1rem;
	margin-bottom: 1.25rem;
}

.panel-top h2 {
	font-size: 1.25rem;
	color: var(--my-dark-gray);
	margin-bottom: 0.25rem;
}

.controls-grid {
	display: grid;
	grid-template-columns: repeat(auto-fit, minmax(14rem, 1fr));
	gap: 1rem;
	align-items: end;
	margin-bottom: 1.25rem;
}

.checkbox-field {
	display: flex;
	align-items: center;
	padding-bottom: 0.45rem;
}

.inline-checkbox {
	display: flex;
	align-items: center;
	gap: 0.5rem;
	font-weight: normal;
	margin: 0;
	cursor: pointer;
}

.inline-checkbox input[type="checkbox"] {
	display: inline-block;
	width: auto;
}

.table-wrap {
	overflow-x: auto;
	background: white;
	border: 1px solid #d5d5d5;
	border-radius: 6px;
	margin-bottom: 1.25rem;
}

.schema-table {
	width: 100%;
	border-collapse: collapse;
	font-size: 0.88rem;
}

.schema-table th,
.schema-table td {
	padding: 0.65rem 0.75rem;
	border-bottom: 1px solid #ececec;
	text-align: left;
	vertical-align: middle;
}

.schema-table th {
	background: var(--my-light-gray);
	color: var(--my-dark-gray);
	font-weight: 600;
}

.col-check {
	width: 4.5rem;
	text-align: center;
}

.col-check input[type="checkbox"] {
	display: inline-block;
	width: 1rem;
	height: 1rem;
	cursor: pointer;
}

.col-name-cell {
	display: flex;
	align-items: center;
	gap: 0.4rem;
	flex-wrap: wrap;
}

.raw-name {
	font-size: 0.75rem;
	color: var(--my-mid-gray);
	margin-top: 0.15rem;
}

.pill {
	font-size: 0.7rem;
	padding: 0.1rem 0.45rem;
	border-radius: 999px;
	font-weight: 600;
}

.pill-embed {
	background: #d8f0e2;
	color: var(--my-dark-green);
}

.pill-model {
	background: #eef2f6;
	color: var(--my-dark-gray);
	border: 1px solid #d8dee6;
}

.pill-unique {
	background: #dcebf5;
	color: var(--my-blue);
}

.type-badge {
	display: inline-block;
	padding: 0.15rem 0.5rem;
	border-radius: 4px;
	font-size: 0.75rem;
	font-weight: 600;
	background: #eceef1;
	color: var(--my-dark-gray);
}

.type-text {
	background: #e6f2ff;
	color: #1c5a99;
}

.type-integer,
.type-real {
	background: #fef3d6;
	color: #8a5a00;
}

.type-date {
	background: #ede7f6;
	color: #512da8;
}

.samples-cell {
	max-width: 24rem;
}

.sample-chip {
	display: inline-block;
	background: var(--my-light-gray);
	border: 1px solid #e0e0e0;
	border-radius: 4px;
	padding: 0.15rem 0.45rem;
	margin: 0.15rem 0.3rem 0.15rem 0;
	font-size: 0.78rem;
	max-width: 18rem;
	overflow: hidden;
	text-overflow: ellipsis;
	white-space: nowrap;
	vertical-align: middle;
}

.panel-footer {
	display: flex;
	justify-content: space-between;
	align-items: center;
	gap: 1rem;
	flex-wrap: wrap;
}

.warn-text {
	color: var(--my-red);
	font-size: 0.88rem;
	font-weight: 600;
}

.btn-secondary {
	background: white;
	color: var(--my-dark-gray);
	border: 1px solid #c8c8cc;
}

.btn-secondary:hover {
	background: var(--my-light-gray);
}

.banner {
	margin-top: 1rem;
	margin-bottom: 1rem;
	padding: 0.75rem 1rem;
	border-radius: 6px;
	font-size: 0.88rem;
}

.banner-error {
	background: #fdecea;
	border: 1px solid #f5c2c0;
	color: #9b1c1c;
}

.status-panel {
	text-align: center;
	padding: 2.5rem 2rem;
}

.status-panel h2 {
	margin-bottom: 0.5rem;
	color: var(--my-dark-gray);
}

.progress-track {
	width: 100%;
	max-width: 30rem;
	height: 10px;
	background: #d8d8dc;
	border-radius: 999px;
	overflow: hidden;
	margin: 1.25rem auto 0.5rem;
}

.progress-bar {
	height: 100%;
	background: var(--my-green);
	transition: width 0.2s ease-out;
}

.progress-bar.indeterminate {
	width: 40%;
	animation: slide 1.1s infinite ease-in-out;
}

@keyframes slide {
	0% {
		transform: translateX(-100%);
	}
	100% {
		transform: translateX(260%);
	}
}

.progress-caption {
	font-size: 0.8rem;
}

.live-metrics {
	display: flex;
	flex-wrap: wrap;
	justify-content: center;
	gap: 0.5rem 1.25rem;
	margin-top: 0.75rem;
	font-size: 0.85rem;
	color: var(--my-mid-gray);
}

.done-panel h2 {
	font-size: 1.5rem;
	margin: 0.5rem 0 1.25rem;
	color: var(--my-dark-gray);
}

.done-badge {
	display: inline-block;
	background: #d8f0e2;
	color: var(--my-dark-green);
	font-weight: 600;
	font-size: 0.8rem;
	padding: 0.25rem 0.65rem;
	border-radius: 999px;
}

.done-badge-warn {
	background: #fef3c7;
	color: #92400e;
}

.banner-warn {
	background: #fffbeb;
	border: 1px solid #f59e0b;
	color: #92400e;
	margin-bottom: 1.25rem;
}

.warn-detail {
	display: block;
	margin-top: 0.35rem;
	font-family: var(--font-mono);
	font-size: 0.78rem;
	word-break: break-word;
}

.stats-grid {
	display: grid;
	grid-template-columns: repeat(auto-fit, minmax(9rem, 1fr));
	gap: 0.75rem;
	margin-bottom: 1.5rem;
}

.stat-card {
	background: white;
	border: 1px solid #ddd;
	border-radius: 6px;
	padding: 0.85rem 1rem;
}

.stat-card dt {
	font-size: 0.78rem;
	color: var(--my-mid-gray);
	margin-bottom: 0.25rem;
}

.stat-card dd {
	font-size: 1.25rem;
	font-weight: 700;
	color: var(--my-dark-gray);
}

.done-actions {
	display: flex;
	gap: 0.75rem;
	align-items: center;
	flex-wrap: wrap;
}

.link-btn {
	text-decoration: none;
	display: inline-flex;
	align-items: center;
}

.existing-datasets {
	margin-top: 1.5rem;
}

.dataset-list {
	list-style: none;
	display: flex;
	flex-direction: column;
	gap: 0.65rem;
}

.dataset-row {
	display: flex;
	justify-content: space-between;
	align-items: center;
	gap: 1rem;
	flex-wrap: wrap;
	background: white;
	border: 1px solid #d5d5d5;
	border-radius: 6px;
	padding: 0.75rem 1rem;
}

.dataset-meta {
	display: flex;
	align-items: center;
	gap: 0.65rem;
	flex-wrap: wrap;
}

.dataset-actions {
	display: flex;
	align-items: center;
	gap: 0.5rem;
}
</style>
