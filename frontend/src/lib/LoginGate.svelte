<script lang="ts">
import { authModel, dispatchAuth } from "./auth/effects";

function handleSubmit(event: SubmitEvent) {
	event.preventDefault();
	dispatchAuth({ type: "LOGIN_SUBMITTED" });
}
</script>

<main class="login-shell">
	<section class="login-card">
		<div class="login-brand">
			<span class="brand-glyph">g</span>
			<h1>gulfi</h1>
		</div>
		<p class="login-subtitle">Ingresá la contraseña de administrador para continuar.</p>

		{#if $authModel.error}
			<div class="login-error" role="alert">{$authModel.error}</div>
		{/if}

		<form class="login-form" onsubmit={handleSubmit}>
			<label class="login-field">
				<span>Contraseña</span>
				<input
					type="password"
					autocomplete="current-password"
					value={$authModel.password}
					oninput={(e) =>
						dispatchAuth({ type: "PASSWORD_CHANGED", value: e.currentTarget.value })}
					required
				/>
			</label>
			<button type="submit" class="btn login-btn" disabled={$authModel.isSubmitting}>
				{$authModel.isSubmitting ? "Verificando..." : "Ingresar"}
			</button>
		</form>
	</section>
</main>

<style>
.login-shell {
	min-height: 100vh;
	display: flex;
	align-items: center;
	justify-content: center;
	padding: 1.5rem;
	background: var(--my-bg);
}

.login-card {
	width: 100%;
	max-width: 24rem;
	background: white;
	border: 1px solid #dfe3e8;
	border-radius: var(--my-border-radius);
	box-shadow: var(--my-shadow);
	padding: 1.75rem 1.85rem;
}

.login-brand {
	display: flex;
	align-items: center;
	gap: 0.6rem;
	margin-bottom: 0.5rem;
}

.brand-glyph {
	display: inline-flex;
	align-items: center;
	justify-content: center;
	width: 30px;
	height: 30px;
	border-radius: 7px;
	background: #181c20;
	color: #ffffff;
	font-weight: 800;
	font-size: 1rem;
}

.login-brand h1 {
	font-size: 1.45rem;
	color: var(--my-dark-gray);
}

.login-subtitle {
	font-size: 0.88rem;
	color: var(--my-mid-gray);
	margin-bottom: 1.25rem;
}

.login-error {
	margin-bottom: 1rem;
	padding: 0.65rem 0.85rem;
	border-radius: 6px;
	background: #fdecea;
	border: 1px solid #f5c2c0;
	color: #9b1c1c;
	font-size: 0.85rem;
}

.login-form {
	display: flex;
	flex-direction: column;
	gap: 1rem;
}

.login-field {
	display: flex;
	flex-direction: column;
	gap: 0.35rem;
	font-size: 0.85rem;
	font-weight: 600;
	color: var(--my-dark-gray);
	margin-bottom: 0;
}

.login-field input {
	width: 100%;
	padding: 0.6rem 0.75rem;
	border: 1px solid #d0d5dd;
	border-radius: 6px;
	font-family: var(--font-mono);
	font-size: 0.9rem;
}

.login-field input:focus {
	outline: 2px solid var(--my-green);
	outline-offset: 1px;
	border-color: var(--my-green);
}

.login-btn {
	width: 100%;
	background: var(--my-green);
	color: white;
	font-weight: 600;
}

.login-btn:hover:not(:disabled) {
	background: var(--my-dark-green);
}

.login-btn:disabled {
	opacity: 0.6;
	cursor: not-allowed;
}
</style>
