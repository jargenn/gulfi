<script lang="ts">
import { onDestroy } from "svelte";
import { catalogModel } from "../lib/catalog/effects";
import { indexModeLabel } from "../lib/catalog/state";
import { createConfigRuntime } from "../lib/config/effects";
import type { ConfigDraft } from "../lib/config/state";

const { model, dispatch, destroy } = createConfigRuntime();
onDestroy(destroy);

function patchField(patch: Partial<ConfigDraft>) {
	dispatch({ type: "FIELD_CHANGED", patch });
}

function handleSubmit(event: SubmitEvent) {
	event.preventDefault();
	dispatch({ type: "SAVE_REQUESTED" });
}
</script>

<main class="config-page">
	<header class="config-header">
		<div>
			<h1>Configuración</h1>
			<p class="subtitle">
				Editá los parámetros de Gulfi, guardá los cambios en el archivo de configuración o
				restaurá los valores por defecto.
			</p>
		</div>
		<div class="header-actions">
			<button
				type="button"
				class="btn btn-secondary"
				disabled={$model.isLoading || $model.isSaving || $model.isResetting}
				onclick={() => dispatch({ type: "REFRESH_REQUESTED" })}
			>
				{$model.isLoading ? "Actualizando..." : "Recargar"}
			</button>
			<button
				type="button"
				class="btn btn-danger-outline"
				disabled={$model.isLoading || $model.isSaving || $model.isResetting || !$model.draft}
				onclick={() => dispatch({ type: "RESET_REQUESTED" })}
			>
				{$model.isResetting ? "Restaurando..." : "Restaurar por defecto"}
			</button>
			<button
				type="submit"
				form="config-form"
				class="btn btn-primary"
				disabled={!$model.isDirty || $model.isLoading || $model.isSaving || $model.isResetting}
			>
				{$model.isSaving ? "Guardando..." : "Guardar cambios"}
			</button>
		</div>
	</header>

	{#if $model.error}
		<div class="banner banner-error" role="alert">{$model.error}</div>
	{/if}

	{#if $model.notice}
		<div
			class="banner"
			class:banner-warn={$model.restartRequired}
			class:banner-success={!$model.restartRequired}
			role="status"
		>
			{$model.notice}
		</div>
	{/if}

	{#if $model.config && $model.draft}
		<form id="config-form" class="config-grid" onsubmit={handleSubmit}>
			<section class="config-card">
				<h2>Entorno</h2>
				<dl class="kv-list">
					<div class="kv-row">
						<dt>Versión de Gulfi</dt>
						<dd><code>v{$model.config.runtime.version}</code></dd>
					</div>
					<div class="kv-row">
						<dt>SQLite</dt>
						<dd><code>{$model.config.runtime.sqlite_version}</code></dd>
					</div>
					<div class="kv-row">
						<dt>Motor vectorial</dt>
						<dd><code>{$model.config.runtime.vector_engine}</code></dd>
					</div>
					{#if $model.config.runtime.config_path}
						<div class="kv-row">
							<dt>Archivo</dt>
							<dd><code class="break-all">{$model.config.runtime.config_path}</code></dd>
						</div>
					{/if}
				</dl>
			</section>

			<section class="config-card">
				<h2>Servidor</h2>
				<div class="field-list">
					<label class="field">
						<span>Nombre</span>
						<input
							type="text"
							value={$model.draft.name}
							oninput={(e) => patchField({ name: e.currentTarget.value })}
							required
						/>
					</label>
					<div class="field-row">
						<label class="field">
							<span>Host (IP)</span>
							<input
								type="text"
								value={$model.draft.host}
								oninput={(e) => patchField({ host: e.currentTarget.value })}
								required
							/>
						</label>
						<label class="field">
							<span>Puerto</span>
							<input
								type="number"
								min="1"
								max="65535"
								value={$model.draft.port}
								oninput={(e) => patchField({ port: e.currentTarget.value })}
								required
							/>
						</label>
					</div>
					<div class="field-row">
						<label class="field">
							<span>Nivel de log</span>
							<input
								type="text"
								value={$model.draft.log_level}
								oninput={(e) => patchField({ log_level: e.currentTarget.value })}
								required
							/>
						</label>
						<label class="field">
							<span>Archivo de log</span>
							<input
								type="text"
								value={$model.draft.log_file}
								oninput={(e) => patchField({ log_file: e.currentTarget.value })}
							/>
						</label>
					</div>
					<label class="checkbox-field">
						<input
							type="checkbox"
							checked={$model.draft.open_browser}
							onchange={(e) => patchField({ open_browser: e.currentTarget.checked })}
						/>
						<span>Abrir navegador al iniciar</span>
					</label>
				</div>
			</section>

			<section class="config-card">
				<h2>Base de datos</h2>
				<div class="field-list">
					<label class="field">
						<span>Ruta del archivo SQLite</span>
						<input
							type="text"
							value={$model.draft.db_path}
							oninput={(e) => patchField({ db_path: e.currentTarget.value })}
							required
						/>
					</label>
					<p class="field-hint">
						Los cambios en servidor, logs o base de datos se guardan en el archivo y requieren
						reiniciar Gulfi para surtir efecto.
					</p>
				</div>
			</section>

			<section class="config-card wide">
				<div class="card-heading">
					<h2>Proveedor de embeddings</h2>
					<span
						class="status-pill"
						class:configured={$model.config.embedding_provider.auth_configured}
					>
						{$model.config.embedding_provider.auth_configured ? "Token configurado" : "Sin token"}
					</span>
				</div>
				<div class="field-list">
					<div class="field-row">
						<label class="field">
							<span>Endpoint URL</span>
							<input
								type="url"
								value={$model.draft.endpoint_url}
								oninput={(e) => patchField({ endpoint_url: e.currentTarget.value })}
								required
							/>
						</label>
						<label class="field">
							<span>Modelo</span>
							<input
								type="text"
								value={$model.draft.model}
								oninput={(e) => patchField({ model: e.currentTarget.value })}
								required
							/>
						</label>
					</div>

					<div class="field-row">
						<label class="field">
							<span>Nuevo token de autenticación</span>
							<input
								type="password"
								autocomplete="off"
								placeholder={$model.config.embedding_provider.auth_configured
									? "Dejá vacío para conservar el token actual"
									: "Opcional (ej. sk-...)"}
								value={$model.draft.auth_token}
								disabled={$model.draft.clear_auth_token}
								oninput={(e) => patchField({ auth_token: e.currentTarget.value })}
							/>
						</label>
						<label class="field">
							<span>Formato de codificación</span>
							<input
								type="text"
								value={$model.draft.encoding_format}
								oninput={(e) => patchField({ encoding_format: e.currentTarget.value })}
							/>
						</label>
					</div>

					{#if $model.config.embedding_provider.auth_configured}
						<label class="checkbox-field">
							<input
								type="checkbox"
								checked={$model.draft.clear_auth_token}
								onchange={(e) => patchField({ clear_auth_token: e.currentTarget.checked })}
							/>
							<span>Eliminar el token configurado al guardar</span>
						</label>
					{/if}

					<div class="field-row four-col">
						<label class="field">
							<span>Dimensiones</span>
							<input
								type="number"
								min="1"
								value={$model.draft.dimensions}
								oninput={(e) => patchField({ dimensions: e.currentTarget.value })}
							/>
						</label>
						<label class="field">
							<span>Tamaño de lote (chunk_size)</span>
							<input
								type="number"
								min="1"
								value={$model.draft.chunk_size}
								oninput={(e) => patchField({ chunk_size: e.currentTarget.value })}
								required
							/>
						</label>
						<label class="field">
							<span>Concurrencia</span>
							<input
								type="number"
								min="1"
								value={$model.draft.concurrency}
								oninput={(e) => patchField({ concurrency: e.currentTarget.value })}
								required
							/>
						</label>
						<label class="field">
							<span>Espera base (segundos)</span>
							<input
								type="number"
								min="0"
								value={$model.draft.base_delay_secs}
								oninput={(e) => patchField({ base_delay_secs: e.currentTarget.value })}
								required
							/>
						</label>
					</div>
				</div>
			</section>

			<section class="config-card wide">
				<h2>Modelos usados por dataset</h2>
				{#if $catalogModel.documents.length === 0}
					<p class="subtitle">Todavía no hay datasets cargados.</p>
				{:else}
					<ul class="dataset-models-list">
						{#each $catalogModel.documents as doc (doc.name)}
							{@const hasVectors = doc.vec_count > 0}
							{@const modelMismatch =
								hasVectors && doc.embedding_model !== $model.config.embedding_provider.model}
							<li class="dataset-model-row">
								<div class="dataset-model-info">
									<strong>{doc.name}</strong>
									<span class="status-pill" class:configured={hasVectors}>
										{indexModeLabel(doc)}
									</span>
								</div>
								<div class="dataset-model-meta">
									{#if hasVectors}
										<code>{doc.embedding_model}</code>
										{#if modelMismatch}
											<span
												class="status-pill mismatch"
												title="Este dataset fue indexado con un modelo distinto al configurado actualmente"
											>
												Difiere del activo
											</span>
										{/if}
									{:else}
										<span class="subtitle">Sin embeddings</span>
									{/if}
								</div>
							</li>
						{/each}
					</ul>
				{/if}
			</section>
		</form>
	{:else if $model.isLoading}
		<section class="config-card">
			<p class="subtitle">Cargando configuración...</p>
		</section>
	{/if}
</main>

<style>
.config-page {
	flex: 1;
	min-height: 0;
	overflow-y: auto;
	padding: 1.5rem 2rem 2.5rem;
	width: 100%;
}

.config-page > * {
	max-width: 64rem;
	margin-left: auto;
	margin-right: auto;
}

.config-header {
	display: flex;
	justify-content: space-between;
	align-items: flex-start;
	gap: 1rem;
	flex-wrap: wrap;
	margin-bottom: 1.5rem;
}

.header-actions {
	display: flex;
	gap: 0.6rem;
	flex-wrap: wrap;
}

.config-header h1 {
	font-size: 1.75rem;
	color: var(--my-dark-gray);
	margin-bottom: 0.35rem;
}

.subtitle {
	color: var(--my-mid-gray);
	font-size: 0.9rem;
}

.config-grid {
	display: grid;
	grid-template-columns: repeat(auto-fit, minmax(19rem, 1fr));
	gap: 1rem;
}

.config-card {
	background: white;
	border: 1px solid #dfe3e8;
	border-radius: var(--my-border-radius);
	box-shadow: var(--my-shadow);
	padding: 1.25rem 1.4rem;
}

.config-card.wide {
	grid-column: 1 / -1;
}

.config-card h2 {
	font-size: 1.05rem;
	color: var(--my-dark-gray);
	margin-bottom: 0.9rem;
	padding-bottom: 0.5rem;
	border-bottom: 1px solid #eef0f3;
}

.card-heading {
	display: flex;
	justify-content: space-between;
	align-items: center;
	gap: 0.75rem;
	margin-bottom: 0.9rem;
	padding-bottom: 0.5rem;
	border-bottom: 1px solid #eef0f3;
}

.card-heading h2 {
	margin-bottom: 0;
	padding-bottom: 0;
	border-bottom: none;
}

.kv-list {
	display: flex;
	flex-direction: column;
	gap: 0.65rem;
}

.kv-row {
	display: flex;
	justify-content: space-between;
	align-items: baseline;
	gap: 1rem;
	flex-wrap: wrap;
	font-size: 0.88rem;
}

.kv-row dt {
	color: var(--my-mid-gray);
	font-weight: 500;
}

.kv-row dd {
	color: var(--my-dark-gray);
	font-weight: 600;
	text-align: right;
}

.kv-row code {
	font-family: var(--font-mono);
	font-size: 0.82rem;
	background: var(--my-light-gray);
	padding: 0.15rem 0.45rem;
	border-radius: 4px;
}

.field-list {
	display: flex;
	flex-direction: column;
	gap: 0.85rem;
}

.field-row {
	display: grid;
	grid-template-columns: repeat(auto-fit, minmax(12rem, 1fr));
	gap: 0.85rem;
}

.field-row.four-col {
	grid-template-columns: repeat(auto-fit, minmax(10rem, 1fr));
}

.field {
	display: flex;
	flex-direction: column;
	gap: 0.3rem;
	margin-bottom: 0;
	font-weight: 500;
	font-size: 0.84rem;
	color: var(--my-mid-gray);
}

.field input {
	width: 100%;
	padding: 0.5rem 0.65rem;
	border: 1px solid #d0d5dd;
	border-radius: 6px;
	font-family: var(--font-mono);
	font-size: 0.85rem;
	color: var(--my-dark-gray);
	background: white;
}

.field input:focus {
	outline: 2px solid var(--my-green);
	outline-offset: 1px;
	border-color: var(--my-green);
}

.field input:disabled {
	background: var(--my-light-gray);
	color: var(--my-mid-gray);
	cursor: not-allowed;
}

.checkbox-field {
	display: inline-flex;
	align-items: center;
	gap: 0.5rem;
	font-size: 0.86rem;
	font-weight: 500;
	color: var(--my-dark-gray);
	cursor: pointer;
	margin-bottom: 0;
}

.checkbox-field input[type="checkbox"] {
	width: 1rem;
	height: 1rem;
	accent-color: var(--my-green);
}

.field-hint {
	font-size: 0.8rem;
	color: var(--my-mid-gray);
	line-height: 1.4;
}

.break-all {
	word-break: break-all;
}

.status-pill {
	display: inline-block;
	font-size: 0.78rem;
	font-weight: 600;
	padding: 0.18rem 0.55rem;
	border-radius: 999px;
	background: #f2f4f7;
	color: var(--my-mid-gray);
}

.status-pill.configured {
	background: #e2efe7;
	color: var(--my-dark-green);
}

.status-pill.mismatch {
	background: #fef6e4;
	color: #8a5a00;
	border: 1px solid #f5d694;
}

.dataset-models-list {
	list-style: none;
	display: flex;
	flex-direction: column;
	gap: 0.65rem;
}

.dataset-model-row {
	display: flex;
	justify-content: space-between;
	align-items: center;
	gap: 0.75rem;
	flex-wrap: wrap;
	padding: 0.55rem 0.75rem;
	background: var(--my-light-gray);
	border-radius: 6px;
	font-size: 0.86rem;
}

.dataset-model-info,
.dataset-model-meta {
	display: flex;
	align-items: center;
	gap: 0.55rem;
	flex-wrap: wrap;
}

.dataset-model-meta code {
	font-family: var(--font-mono);
	font-size: 0.82rem;
	background: white;
	padding: 0.15rem 0.45rem;
	border-radius: 4px;
	border: 1px solid #dfe3e8;
}

.btn-primary {
	background: var(--my-green);
	color: white;
}

.btn-primary:hover:not(:disabled) {
	background: var(--my-dark-green);
}

.btn-secondary {
	background: white;
	color: var(--my-dark-gray);
	border: 1px solid #d0d5dd;
}

.btn-secondary:hover:not(:disabled) {
	background: var(--my-light-gray);
}

.btn-danger-outline {
	background: white;
	color: var(--my-red);
	border: 1px solid #f0b4b0;
}

.btn-danger-outline:hover:not(:disabled) {
	background: #fdecea;
}

.btn:disabled {
	opacity: 0.55;
	cursor: not-allowed;
}

.banner {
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

.banner-success {
	background: #e6f4ec;
	border: 1px solid #b7dfc6;
	color: var(--my-dark-green);
}

.banner-warn {
	background: #fef6e4;
	border: 1px solid #f5d694;
	color: #8a5a00;
}
</style>
