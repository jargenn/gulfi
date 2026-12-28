<script lang="ts">
import { authModel, dispatchAuth } from "./auth/effects";

let showPassword = $state(false);
const currentYear = new Date().getFullYear();

function handleSubmit(event: SubmitEvent) {
	event.preventDefault();
	dispatchAuth({ type: "LOGIN_SUBMITTED" });
}
</script>

<main class="login-split">
	<section class="login-pane">
		<div class="login-column">
			<header class="login-brand">
				<img
					src="/api/auth/branding/logo"
					alt=""
					class="brand-logo"
				/>
				<span class="brand-name">{$authModel.appName}</span>
			</header>

			<div class="login-intro">
				<h1>Bienvenido</h1>
				<p>Ingresá la contraseña de administrador para acceder a tu cuenta.</p>
			</div>

			<form class="login-form" onsubmit={handleSubmit}>
				<label class="login-field">
					<span class="field-label">
						Contraseña <span class="required-mark" aria-hidden="true">*</span>
					</span>
					<div class="password-control">
						<input
							class="password-input"
							type={showPassword ? "text" : "password"}
							autocomplete="current-password"
							placeholder="••••••••••••"
							value={$authModel.password}
							oninput={(e) =>
								dispatchAuth({
									type: "PASSWORD_CHANGED",
									value: e.currentTarget.value,
								})}
							required
						/>
						<button
							type="button"
							class="password-toggle"
							aria-label={showPassword ? "Ocultar contraseña" : "Mostrar contraseña"}
							title={showPassword ? "Ocultar contraseña" : "Mostrar contraseña"}
							onclick={() => (showPassword = !showPassword)}
						>
							{#if showPassword}
								<svg
									xmlns="http://www.w3.org/2000/svg"
									width="18"
									height="18"
									viewBox="0 0 24 24"
									fill="none"
									stroke="currentColor"
									stroke-width="1.9"
									stroke-linecap="round"
									stroke-linejoin="round"
									aria-hidden="true"
								>
									<path d="M10.733 5.076a10.744 10.744 0 0 1 11.205 6.575 1 1 0 0 1 0 .696 10.747 10.747 0 0 1-1.444 2.49" />
									<path d="M14.084 14.158a3 3 0 0 1-4.242-4.242" />
									<path d="M17.479 17.499a10.75 10.75 0 0 1-15.417-5.151 1 1 0 0 1 0-.696 10.75 10.75 0 0 1 4.446-5.143" />
									<path d="m2 2 20 20" />
								</svg>
							{:else}
								<svg
									xmlns="http://www.w3.org/2000/svg"
									width="18"
									height="18"
									viewBox="0 0 24 24"
									fill="none"
									stroke="currentColor"
									stroke-width="1.9"
									stroke-linecap="round"
									stroke-linejoin="round"
									aria-hidden="true"
								>
									<path d="M2.062 12.348a1 1 0 0 1 0-.696 10.75 10.75 0 0 1 19.876 0 1 1 0 0 1 0 .696 10.75 10.75 0 0 1-19.876 0" />
									<circle cx="12" cy="12" r="3" />
								</svg>
							{/if}
						</button>
					</div>
				</label>

				{#if $authModel.error}
					<div class="login-error" role="alert">{$authModel.error}</div>
				{/if}

				<button type="submit" class="btn login-btn" disabled={$authModel.isSubmitting}>
					{$authModel.isSubmitting ? "Verificando..." : "Ingresar"}
				</button>
			</form>

			<footer class="login-footer">
				© {$authModel.appName} {currentYear}
			</footer>
		</div>
	</section>

	<aside class="showcase-pane" aria-hidden="true">
		<div class="showcase-copy">
			<h2>Búsqueda híbrida rápida sobre todos tus datasets</h2>
			<p>Full-text, búsqueda semántica, filtros e historial en un solo lugar.</p>
		</div>

		<div class="showcase-frame">
			<img
				src="/api/auth/branding/login-image"
				alt=""
				class="showcase-image"
			/>
		</div>
	</aside>
</main>

<style>
.login-split {
	display: grid;
	grid-template-columns: 1fr 1fr;
	width: 100%;
	height: 100vh;
	overflow: hidden;
	background: var(--surface-canvas);
}

.login-pane {
	display: flex;
	align-items: center;
	justify-content: center;
	padding: 2rem;
	background: var(--surface-sidebar);
	overflow-y: auto;
}

.login-column {
	width: 100%;
	max-width: 23rem;
	display: flex;
	flex-direction: column;
}

.login-brand {
	display: inline-flex;
	align-items: center;
	gap: 0.65rem;
	margin-bottom: 2.25rem;
}

.brand-logo {
	width: 32px;
	height: 32px;
	object-fit: contain;
	border-radius: 7px;
	flex-shrink: 0;
}

.brand-name {
	font-size: 1.15rem;
	font-weight: 700;
	letter-spacing: -0.01em;
	color: var(--text-primary);
}

.login-intro {
	margin-bottom: 1.65rem;
}

.login-intro h1 {
	font-size: 1.55rem;
	font-weight: 700;
	letter-spacing: -0.02em;
	color: var(--text-primary);
	margin-bottom: 0.45rem;
}

.login-intro p {
	font-size: 0.92rem;
	line-height: 1.5;
	color: var(--text-muted);
}

.login-form {
	display: flex;
	flex-direction: column;
	gap: 1.1rem;
}

.login-field {
	display: flex;
	flex-direction: column;
	gap: 0.4rem;
	margin-bottom: 0;
}

.field-label {
	font-size: 0.85rem;
	font-weight: 600;
	color: var(--text-secondary);
}

.required-mark {
	color: var(--my-red);
}

.password-control {
	position: relative;
	display: flex;
	align-items: center;
}

.password-input {
	width: 100%;
	padding: 0.65rem 2.6rem 0.65rem 0.85rem;
	border: 1px solid var(--border-strong);
	border-radius: var(--my-border-radius);
	background: var(--surface-canvas);
	color: var(--text-primary);
	font-family: var(--font-mono);
	font-size: 0.92rem;
	transition:
		border-color 140ms ease,
		box-shadow 140ms ease;
}

.password-input::placeholder {
	color: var(--text-muted);
	opacity: 0.65;
}

.password-input:focus {
	outline: none;
	border-color: var(--my-green);
	box-shadow: 0 0 0 3px rgba(46, 125, 82, 0.16);
}

.password-toggle {
	position: absolute;
	right: 0.45rem;
	display: inline-flex;
	align-items: center;
	justify-content: center;
	width: 32px;
	height: 32px;
	border: none;
	border-radius: 6px;
	background: transparent;
	color: var(--text-muted);
	cursor: pointer;
	transition:
		color 120ms ease,
		background-color 120ms ease;
}

.password-toggle:hover {
	color: var(--text-primary);
	background: var(--surface-hover);
}

.login-error {
	padding: 0.75rem 0.9rem;
	border-radius: var(--my-border-radius);
	background: #fef2f2;
	border: 1px solid #f0c0bc;
	color: #9b1c1c;
	font-size: 0.86rem;
	line-height: 1.45;
}

.login-btn {
	width: 100%;
	padding: 0.7rem 1rem;
	border-radius: var(--my-border-radius);
	background: linear-gradient(180deg, var(--my-green) 0%, var(--my-dark-green) 100%);
	color: #ffffff;
	font-size: 0.95rem;
	font-weight: 600;
	box-shadow: 0 1px 2px rgba(16, 24, 40, 0.08);
	transition:
		filter 140ms ease,
		transform 120ms ease,
		opacity 140ms ease;
}

.login-btn:hover:not(:disabled) {
	filter: brightness(1.05);
}

.login-btn:active:not(:disabled) {
	transform: translateY(0.5px);
}

.login-btn:disabled {
	opacity: 0.6;
	cursor: not-allowed;
}

.login-footer {
	margin-top: 1.75rem;
	text-align: center;
	font-size: 0.8rem;
	color: var(--text-muted);
}

.showcase-pane {
	position: relative;
	display: flex;
	flex-direction: column;
	background: linear-gradient(155deg, var(--my-green) 0%, var(--my-dark-green) 100%);
	color: #ffffff;
	overflow: hidden;
	padding: 4.5rem 0 0 4rem;
}

.showcase-copy {
	max-width: 34rem;
	padding-right: 3.5rem;
	margin-bottom: 2.75rem;
	flex-shrink: 0;
}

.showcase-copy h2 {
	font-size: clamp(1.65rem, 2.4vw, 2.25rem);
	font-weight: 400;
	line-height: 1.24;
	letter-spacing: -0.02em;
	color: #ffffff;
	margin-bottom: 1rem;
}

.showcase-copy p {
	font-size: 1rem;
	line-height: 1.5;
	color: rgba(255, 255, 255, 0.84);
}

.showcase-frame {
	position: relative;
	flex: 1;
	min-height: 0;
	margin-left: 1rem;
	border-top-left-radius: 18px;
	border-top: 10px solid #111827;
	border-left: 10px solid #111827;
	background: var(--surface-canvas);
	box-shadow: -12px 16px 40px rgba(17, 24, 39, 0.28);
	overflow: hidden;
}

.showcase-image {
	display: block;
	width: 100%;
	height: 100%;
	object-fit: cover;
	object-position: top left;
}

@media (max-width: 900px) {
	.login-split {
		grid-template-columns: 1fr;
	}

	.showcase-pane {
		display: none;
	}
}
</style>
