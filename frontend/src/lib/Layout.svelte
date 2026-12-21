<header class="top-bar">
	<a href="/" class="brand">gulfi</a>
	<a href="/ingest" class="top-bar-cta">+ Cargar dataset</a>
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
	border-bottom: 1px solid #2b3238;
}

.brand {
	color: white;
	text-decoration: none;
	font-weight: 700;
	letter-spacing: 0.04em;
	font-size: 1.05rem;
}

.top-bar-cta {
	display: inline-flex;
	align-items: center;
	padding: 0.35rem 0.75rem;
	background: var(--my-green);
	color: white;
	font-weight: 600;
	font-size: 0.82rem;
	border-radius: 6px;
	text-decoration: none;
	transition: background-color 150ms ease;
}

.top-bar-cta:hover {
	background: var(--my-dark-green);
}
</style>
