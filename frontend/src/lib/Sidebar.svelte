<script lang="ts">
import { authModel, logout } from "./auth/effects";

let {
	expanded = true,
	currentPath = "/",
	onNavigate,
}: {
	expanded?: boolean;
	currentPath?: string;
	onNavigate?: (path: string) => void;
} = $props();

function isActive(path: string) {
	return currentPath === path;
}
</script>

<aside class="sidebar" class:expanded>
	<nav aria-label="Navegación principal">
		<ul>
			<li>
				<a
					href="/"
					class="nav-link"
					class:active={isActive("/")}
					title="Búsqueda"
					onclick={() => onNavigate?.("/")}
				>
					{#if expanded}
						<span class="nav-label">Búsqueda</span>
					{/if}
					<span class="nav-icon" aria-hidden="true">
						<svg
							xmlns="http://www.w3.org/2000/svg"
							width="19"
							height="19"
							viewBox="0 0 24 24"
							fill="none"
							stroke="currentColor"
							stroke-width="2"
							stroke-linecap="round"
							stroke-linejoin="round"
						>
							<circle cx="11" cy="11" r="8" />
							<path d="m21 21-4.3-4.3" />
						</svg>
					</span>
				</a>
			</li>

			<li>
				<a
					href="/ingest"
					class="nav-link"
					class:active={isActive("/ingest")}
					title="Cargar dataset"
					onclick={() => onNavigate?.("/ingest")}
				>
					{#if expanded}
						<span class="nav-label">Cargar</span>
					{/if}
					<span class="nav-icon" aria-hidden="true">
						<svg
							xmlns="http://www.w3.org/2000/svg"
							width="19"
							height="19"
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
					</span>
				</a>
			</li>

			<li>
				<a
					href="/favorites"
					class="nav-link"
					class:active={isActive("/favorites")}
					title="Favoritos"
					onclick={() => onNavigate?.("/favorites")}
				>
					{#if expanded}
						<span class="nav-label">Favoritos</span>
					{/if}
					<span class="nav-icon" aria-hidden="true">
						<svg
							xmlns="http://www.w3.org/2000/svg"
							width="19"
							height="19"
							viewBox="0 0 24 24"
							fill="none"
							stroke="currentColor"
							stroke-width="2"
							stroke-linecap="round"
							stroke-linejoin="round"
						>
							<path
								d="M11.525 2.295a.53.53 0 0 1 .95 0l2.31 4.679a2.123 2.123 0 0 0 1.595 1.16l5.166.756a.53.53 0 0 1 .294.904l-3.736 3.638a2.123 2.123 0 0 0-.611 1.878l.882 5.14a.53.53 0 0 1-.771.56l-4.618-2.428a2.122 2.122 0 0 0-1.973 0L6.396 21.01a.53.53 0 0 1-.77-.56l.881-5.139a2.122 2.122 0 0 0-.611-1.879L2.16 9.795a.53.53 0 0 1 .294-.906l5.165-.755a2.122 2.122 0 0 0 1.597-1.16z"
							/>
						</svg>
					</span>
				</a>
			</li>

			<li>
				<a
					href="/history"
					class="nav-link"
					class:active={isActive("/history")}
					title="Historial"
					onclick={() => onNavigate?.("/history")}
				>
					{#if expanded}
						<span class="nav-label">Historial</span>
					{/if}
					<span class="nav-icon" aria-hidden="true">
						<svg
							xmlns="http://www.w3.org/2000/svg"
							width="19"
							height="19"
							viewBox="0 0 24 24"
							fill="none"
							stroke="currentColor"
							stroke-width="2"
							stroke-linecap="round"
							stroke-linejoin="round"
						>
							<path d="M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8" />
							<path d="M3 3v5h5" />
							<path d="M12 7v5l4 2" />
						</svg>
					</span>
				</a>
			</li>

			<li class="nav-spacer" aria-hidden="true"></li>

			<li>
				<a
					href="/config"
					class="nav-link"
					class:active={isActive("/config")}
					title="Configuración"
					onclick={() => onNavigate?.("/config")}
				>
					{#if expanded}
						<span class="nav-label">Configuración</span>
					{/if}
					<span class="nav-icon" aria-hidden="true">
						<svg
							xmlns="http://www.w3.org/2000/svg"
							width="19"
							height="19"
							viewBox="0 0 24 24"
							fill="none"
							stroke="currentColor"
							stroke-width="2"
							stroke-linecap="round"
							stroke-linejoin="round"
						>
							<path
								d="M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z"
							/>
							<circle cx="12" cy="12" r="3" />
						</svg>
					</span>
				</a>
			</li>

			{#if $authModel.enabled && $authModel.authenticated}
				<li>
					<button
						type="button"
						class="nav-link nav-btn"
						title="Cerrar sesión"
						onclick={logout}
					>
						{#if expanded}
							<span class="nav-label">Cerrar sesión</span>
						{/if}
						<span class="nav-icon" aria-hidden="true">
							<svg
								xmlns="http://www.w3.org/2000/svg"
								width="19"
								height="19"
								viewBox="0 0 24 24"
								fill="none"
								stroke="currentColor"
								stroke-width="2"
								stroke-linecap="round"
								stroke-linejoin="round"
							>
								<path d="M9 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h4" />
								<polyline points="16 17 21 12 16 7" />
								<line x1="21" x2="9" y1="12" y2="12" />
							</svg>
						</span>
					</button>
				</li>
			{/if}
		</ul>
	</nav>
</aside>

<style>
.sidebar {
	width: 56px;
	flex-shrink: 0;
	background: var(--surface-sidebar);
	border-right: 1px solid var(--border-subtle);
	padding: 0.65rem 0.5rem;
	display: flex;
	flex-direction: column;
	transition: width 150ms cubic-bezier(0.2, 0, 0, 1);
}

.sidebar.expanded {
	width: 216px;
	padding: 0.65rem 0.7rem;
}

.sidebar nav,
.sidebar ul {
	display: flex;
	flex-direction: column;
	flex: 1;
	list-style: none;
	gap: 0.3rem;
	margin: 0;
	padding: 0;
}

.nav-spacer {
	flex: 1;
}

.nav-link {
	display: flex;
	align-items: center;
	justify-content: center;
	gap: 0.7rem;
	height: 40px;
	padding: 0 0.55rem;
	border-radius: 8px;
	color: var(--text-muted);
	text-decoration: none;
	font-size: 0.94rem;
	font-weight: 500;
	border: 1px solid transparent;
	transition:
		background-color 120ms ease,
		color 120ms ease,
		border-color 120ms ease,
		box-shadow 120ms ease;
}

.sidebar.expanded .nav-link {
	justify-content: space-between;
	padding: 0 0.75rem;
}

.nav-link:hover {
	color: var(--text-primary);
	background: rgba(17, 24, 39, 0.045);
}

.nav-btn {
	width: 100%;
	background: transparent;
	cursor: pointer;
	font-family: inherit;
}

.nav-link.active {
	background: var(--surface-canvas);
	color: var(--text-primary);
	font-weight: 600;
	border-color: var(--border-subtle);
	box-shadow: 0 1px 2px rgba(16, 24, 40, 0.05);
}

.nav-icon {
	display: inline-flex;
	align-items: center;
	justify-content: center;
	flex-shrink: 0;
}

.nav-label {
	white-space: nowrap;
	overflow: hidden;
	text-overflow: ellipsis;
}
</style>
