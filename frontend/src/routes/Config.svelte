<script lang="ts">
import { onDestroy } from "svelte";
import { createConfigRuntime } from "../lib/config/effects";

const { model, dispatch, destroy } = createConfigRuntime();
onDestroy(destroy);
</script>

<main class="config-page">
	<header class="config-header">
		<div>
			<h1>Configuración activa</h1>
			<p class="subtitle">
				Parámetros actuales con los que se está ejecutando esta instancia de Gulfi.
			</p>
		</div>
		<button
			type="button"
			class="btn btn-secondary"
			disabled={$model.isLoading}
			onclick={() => dispatch({ type: "REFRESH_REQUESTED" })}
		>
			{$model.isLoading ? "Actualizando..." : "Recargar"}
		</button>
	</header>

	{#if $model.error}
		<div class="banner banner-error" role="alert">{$model.error}</div>
	{/if}

	{#if $model.config}
		<div class="config-grid">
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
				</dl>
			</section>

			<section class="config-card">
				<h2>Servidor</h2>
				<dl class="kv-list">
					<div class="kv-row">
						<dt>Nombre</dt>
						<dd><code>{$model.config.application.name}</code></dd>
					</div>
					<div class="kv-row">
						<dt>Dirección</dt>
						<dd>
							<code>{$model.config.application.host}:{$model.config.application.port}</code>
						</dd>
					</div>
					<div class="kv-row">
						<dt>Nivel de log</dt>
						<dd><code>{$model.config.application.log_level}</code></dd>
					</div>
					<div class="kv-row">
						<dt>Abrir navegador al iniciar</dt>
						<dd>{$model.config.application.open_browser ? "Sí" : "No"}</dd>
					</div>
				</dl>
			</section>

			<section class="config-card">
				<h2>Base de datos</h2>
				<dl class="kv-list">
					<div class="kv-row">
						<dt>Ruta</dt>
						<dd><code class="break-all">{$model.config.database.path}</code></dd>
					</div>
				</dl>
			</section>

			<section class="config-card wide">
				<h2>Proveedor de embeddings</h2>
				<dl class="kv-list">
					<div class="kv-row">
						<dt>Endpoint</dt>
						<dd>
							<code class="break-all">{$model.config.embedding_provider.endpoint_url}</code>
						</dd>
					</div>
					<div class="kv-row">
						<dt>Modelo</dt>
						<dd><code>{$model.config.embedding_provider.model}</code></dd>
					</div>
					<div class="kv-row">
						<dt>Autenticación</dt>
						<dd>
							<span
								class="status-pill"
								class:configured={$model.config.embedding_provider.auth_configured}
							>
								{$model.config.embedding_provider.auth_configured
									? "Token configurado"
									: "Sin token"}
							</span>
						</dd>
					</div>
					<div class="kv-row">
						<dt>Dimensiones</dt>
						<dd>
							<code>{$model.config.embedding_provider.dimensions}</code>
						</dd>
					</div>
					<div class="kv-row">
						<dt>Formato de codificación</dt>
						<dd>
							<code>{$model.config.embedding_provider.encoding_format}</code>
						</dd>
					</div>
					<div class="kv-row">
						<dt>Tamaño de lote (chunk_size)</dt>
						<dd><code>{$model.config.embedding_provider.chunk_size}</code></dd>
					</div>
					<div class="kv-row">
						<dt>Concurrencia</dt>
						<dd><code>{$model.config.embedding_provider.concurrency}</code></dd>
					</div>
					<div class="kv-row">
						<dt>Espera base (reintentos)</dt>
						<dd><code>{$model.config.embedding_provider.base_delay_secs} s</code></dd>
					</div>
				</dl>
			</section>
		</div>
	{:else if $model.isLoading}
		<section class="config-card">
			<p class="subtitle">Cargando configuración...</p>
		</section>
	{/if}
</main>

<style>
.config-page {
	max-width: 64rem;
	margin: 1.5rem auto;
	padding: 0 1.5rem 2rem;
	width: 100%;
}

.config-header {
	display: flex;
	justify-content: space-between;
	align-items: flex-start;
	gap: 1rem;
	flex-wrap: wrap;
	margin-bottom: 1.5rem;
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
	font-family: "Roboto Mono", monospace;
	font-size: 0.82rem;
	background: var(--my-light-gray);
	padding: 0.15rem 0.45rem;
	border-radius: 4px;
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

.btn-secondary {
	background: white;
	color: var(--my-dark-gray);
	border: 1px solid #d0d5dd;
}

.btn-secondary:hover {
	background: var(--my-light-gray);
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
</style>
