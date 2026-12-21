<script lang="ts">
import { stripHtml } from "./search/state";

let {
	columns,
	row,
	rowNumber,
	onClose,
}: {
	columns: string[];
	row: string[];
	rowNumber: number;
	onClose: () => void;
} = $props();

let copiedIndex = $state<number | null>(null);

async function copyCell(index: number, value: string) {
	try {
		await navigator.clipboard.writeText(stripHtml(value));
		copiedIndex = index;
		window.setTimeout(() => {
			if (copiedIndex === index) copiedIndex = null;
		}, 1200);
	} catch {
		// Clipboard may be unavailable in non-secure contexts
	}
}
</script>

<svelte:window
	onkeydown={(e) => {
		if (e.key === "Escape") onClose();
	}}
/>

<div
	class="drawer-backdrop"
	role="button"
	tabindex="0"
	aria-label="Cerrar detalle"
	onclick={onClose}
	onkeydown={(e) => {
		if (e.key === "Enter" || e.key === " ") onClose();
	}}
>
	<div
		class="drawer-panel"
		role="dialog"
		aria-modal="true"
		aria-label="Detalle del resultado"
		tabindex="-1"
		onclick={(e) => e.stopPropagation()}
		onkeydown={(e) => e.stopPropagation()}
	>
		<header class="drawer-header">
			<h2>Resultado #{rowNumber}</h2>
			<button type="button" class="drawer-close" onclick={onClose}>
				Cerrar
			</button>
		</header>

		<dl class="drawer-fields">
			{#each columns as col, idx (col)}
				<div class="drawer-field">
					<div class="drawer-field-head">
						<dt>{col}</dt>
						{#if row[idx]}
							<button
								type="button"
								class="copy-btn"
								onclick={() => copyCell(idx, row[idx] ?? "")}
							>
								{copiedIndex === idx ? "Copiado" : "Copiar"}
							</button>
						{/if}
					</div>
					<dd>
						{#if row[idx]}
							{@html row[idx]}
						{:else}
							<span class="empty-val">—</span>
						{/if}
					</dd>
				</div>
			{/each}
		</dl>
	</div>
</div>

<style>
.drawer-backdrop {
	position: fixed;
	inset: 0;
	background: rgba(16, 20, 24, 0.45);
	display: flex;
	justify-content: flex-end;
	z-index: 1000;
	animation: fade-in 150ms cubic-bezier(0.2, 0, 0, 1);
}

.drawer-panel {
	width: min(34rem, 92vw);
	height: 100%;
	background: white;
	color: var(--my-dark-gray);
	border: none;
	border-left: 1px solid #dfe3e8;
	padding: 0;
	display: flex;
	flex-direction: column;
	box-shadow: -8px 0 28px rgba(0, 0, 0, 0.16);
	animation: slide-in 160ms cubic-bezier(0.2, 0, 0, 1);
}

.drawer-header {
	display: flex;
	justify-content: space-between;
	align-items: center;
	padding: 1rem 1.25rem;
	border-bottom: 1px solid #e5e8ec;
}

.drawer-header h2 {
	font-size: 1.05rem;
	font-weight: 600;
}

.drawer-close {
	padding: 0.35rem 0.7rem;
	font-size: 0.82rem;
	background: var(--my-light-gray);
	color: var(--my-dark-gray);
	border: 1px solid #d5d9df;
	border-radius: 6px;
	cursor: pointer;
}

.drawer-fields {
	flex: 1;
	overflow-y: auto;
	padding: 1rem 1.25rem;
	display: flex;
	flex-direction: column;
	gap: 0.9rem;
}

.drawer-field {
	border: 1px solid #eceff2;
	border-radius: 8px;
	padding: 0.75rem 0.9rem;
	background: #fafbfc;
}

.drawer-field-head {
	display: flex;
	justify-content: space-between;
	align-items: center;
	margin-bottom: 0.35rem;
}

.drawer-field dt {
	font-size: 0.78rem;
	font-weight: 700;
	text-transform: uppercase;
	letter-spacing: 0.04em;
	color: var(--my-mid-gray);
}

.drawer-field dd {
	font-size: 0.9rem;
	line-height: 1.5;
	word-break: break-word;
	color: var(--my-dark-gray);
}

.copy-btn {
	font-size: 0.74rem;
	padding: 0.15rem 0.45rem;
	background: white;
	border: 1px solid #d5d9df;
	border-radius: 4px;
	color: var(--my-dark-gray);
	cursor: pointer;
}

.copy-btn:hover {
	border-color: var(--my-dark-green);
	color: var(--my-dark-green);
}

.empty-val {
	color: var(--my-mid-gray);
}

@keyframes fade-in {
	from {
		opacity: 0;
	}
	to {
		opacity: 1;
	}
}

@keyframes slide-in {
	from {
		transform: translateX(16px);
	}
	to {
		transform: translateX(0);
	}
}
</style>
