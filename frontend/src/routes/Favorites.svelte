<script lang="ts">
import { onDestroy } from "svelte";
import Empty from "../lib/Empty.svelte";
import { createFavoritesRuntime } from "../lib/favorites/effects";
import { getBgColor } from "../lib/utils";

const { model, dispatch, destroy } = createFavoritesRuntime();
onDestroy(destroy);
</script>

<main class="main-content">
    {#if $model.items.length > 0}
        <div class="legend">
            <div class="legend-title">Referencia</div>
            <div class="legend-item">
                <span class="color-sample fts"></span>
                <span class="legend-text">Full Text Search </span>
            </div>
            <div class="legend-item">
                <span class="color-sample reciprocal-rank-fusion"></span>
                <span class="legend-text">Reciprocal Rank Fusion</span>
            </div>
        </div>

        <div class="list-header">
            <h2 class="list-title">Favoritos</h2>
        </div>
        <div class="card-container">
            {#each $model.items as fav (fav.id)}
                <div class="card" id="card-{fav.nombre}">
                    <h3 class="card-title">{fav.nombre}</h3>
                    <div class="card-date">{fav.fecha}</div>
                    <div class="tag-list">
                        {#each fav.busquedas as busqueda}
                            <span
                                class="tag {getBgColor(busqueda[1])}"
                                data-tooltip={`La búsqueda fue con: ${busqueda[1]}`}
                                >#{busqueda[0]}</span
                            >
                        {/each}
                    </div>
                    <div class="card-content wrap-text">
                        {fav.data.slice(0, 300)}...
                    </div>
                    <div class="card-footer">
                        <button
                            onclick={() =>
                                dispatch({
                                    type: "DELETE_REQUESTED",
                                    nombre: fav.nombre,
                                })}
                            class="btn delete-button"
                            aria-label="Borrar de favoritos"
                            title="Borrar de favoritos"
                        >
                            Borrar
                        </button>
                        <button
                            class="btn search-button"
                            onclick={() =>
                                dispatch({
                                    type: "DOWNLOAD_CSV_REQUESTED",
                                    data: fav.data,
                                    nombre: fav.nombre,
                                })}
                            aria-label="Descargar"
                            title="Descargar"
                        >
                            Descargar
                        </button>
                    </div>
                </div>
            {/each}
        </div>
    {:else}
        <Empty
            titulo="No tienes ningún favorito"
            motivo="Parece que aún no has agregado ningún favorito. Guarda tus
                búsquedas más importantes para acceder a ellas fácilmente en el
                futuro."
            solucion="Empieza explorando y haz clic en el botón 'Guardar como favorito' para añadir uno."
        />
    {/if}
</main>
