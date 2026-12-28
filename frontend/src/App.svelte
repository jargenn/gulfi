<script lang="ts">
import { RouterContext, RouterView } from "@dvcol/svelte-simple-router/components";
import type { Route, RouterOptions } from "@dvcol/svelte-simple-router/models";
import Layout from "./lib/Layout.svelte";
import LoginGate from "./lib/LoginGate.svelte";
import { authModel } from "./lib/auth/effects";
import Config from "./routes/Config.svelte";
import Fallback from "./routes/Fallback.svelte";
import Favorites from "./routes/Favorites.svelte";
import History from "./routes/History.svelte";
import Home from "./routes/Home.svelte";
import Ingest from "./routes/Ingest.svelte";

const RouteName = {
    Home: "home",
    Ingest: "ingest",
    Favorites: "favorites",
    History: "history",
    Config: "config",
    Fallback: "fallback",
} as const;

type RouteNames = (typeof RouteName)[keyof typeof RouteName];

export const routes: Readonly<Route<RouteNames>[]> = [
    {
        name: RouteName.Home,
        path: "/",
        component: Home,
    },

    {
        name: RouteName.Ingest,
        path: "/ingest",
        component: Ingest,
    },

    {
        name: RouteName.Favorites,
        path: "/favorites",
        component: Favorites,
    },

    {
        name: RouteName.History,
        path: "/history",
        component: History,
    },

    {
        name: RouteName.Config,
        path: "/config",
        component: Config,
    },

    {
        name: RouteName.Fallback,
        path: "*",
        component: Fallback,
    },
] as const;

export const options: RouterOptions<RouteNames> = { routes } as const;
</script>

{#if !$authModel.checked}
    <div style="min-height:100vh;display:flex;align-items:center;justify-content:center;color:var(--my-mid-gray);">
        Cargando...
    </div>
{:else if $authModel.enabled && !$authModel.authenticated}
    <LoginGate />
{:else}
    <RouterContext {options}>
        <Layout>
            <RouterView />
        </Layout>
    </RouterContext>
{/if}

{#if import.meta.env.DEV}
    {#await import("sv-agentation") then { Agentation }}
        <Agentation workspaceRoot={__SV_AGENTATION_WORKSPACE_ROOT__} />
    {/await}
{/if}
