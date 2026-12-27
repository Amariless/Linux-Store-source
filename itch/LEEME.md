# itch.io en Linux Store

Todo lo de itch.io está en esta carpeta porque es la parte que antes puede
romperse: depende de un servicio y de un programa (butler) de otros. Este
documento está escrito para quien tenga que arreglarla, persona o IA, sin
conocer el resto del proyecto. Si solo te dan esta carpeta, puedes proponer los
cambios; para compilar y probar hace falta el repositorio entero.

## Primero: qué se ha roto

```bash
python3 itch/pruebas/comprobar.py            # listas, fichas y versión de butler (30 s, sin cuenta)
python3 itch/pruebas/comprobar.py --butler   # además baja butler y mira que entienda todo lo que se le pide
```

Cada línea que diga `MAL` indica debajo el archivo que hay que tocar. En la app,
la pestaña avisa con uno de estos títulos:

| Lo que dice la app | Qué significa | Dónde se arregla |
|---|---|---|
| Sin conexión con itch.io | No hay internet, o han cambiado el dominio | `itch.json` → `site` |
| itch.io no funciona ahora | itch.io devuelve errores 5xx o 429 | Nada: se pasa solo. Antes de decirlo ya lo ha intentado tres veces en unos 4 s |
| itch.io ha cambiado | Contesta, pero con otro formato | `rust/web.rs` (listas y fichas) |
| El instalador de itch.io falla | butler no arranca o ya no entiende algo | `itch.json` → `butler`, y `rust/mod.rs` |
| Hace falta tu cuenta de itch.io | Sesión caducada o clave anulada | Nada, salvo que falle siempre: `rust/entrar.rs` |

Lo que decía itch.io o butler, tal cual, está en «Detalles» dentro del aviso.

Lo que contestó exactamente queda en `~/.local/state/linux-store/registro.log`
(el botón «Abrir el registro» del propio aviso abre esa carpeta): la dirección,
el código HTTP y la hora. Si sale «HTTP 429», itch.io está limitando a este
equipo por pedir mucho; con «HTTP 5xx», el fallo es suyo.

## Lo que ya se arregla solo

Antes de tocar nada, la app intenta esto por su cuenta:

1. **Leerlo de otra manera.** Si falla el RSS, la lista sale de la página web; si
   falla `data.json`, la ficha también (`parse_cells` y `parse_basic` en
   `web.rs`). Se nota en que faltan detalles.
2. **Un arreglo publicado.** Busca `itch-arreglo.json` en la última versión de
   Linux Store: un `itch.json` corregido y firmado. Lo mira una vez al día al
   abrir la pestaña y cada vez que algo falla (`config::refresh`, con lo común
   en `src-tauri/src/fixes.rs`).
3. **Otro butler.** Si el que hay no entiende algo, prueba el último, que solo se
   usa si contesta a todo (`itch_heal`).
4. **La versión web.** Si nada sirve, el aviso ofrece la página de itch.io en una
   ventana de la app (`ventana.rs`). Lo que se descargue ahí se instala sin
   butler ni cuenta (`archivo.rs`).

## Publicar un arreglo sin sacar otra versión

Vale para todo lo que está en `itch.json`: direcciones, filtros, la versión de
butler y las marcas (`marks`) por las que se reconoce cada cosa en las páginas.

1. Corrige `itch.json` y **sube `revision`**: solo se usa si es mayor que la que
   lleva la app.
2. `itch/publicar-arreglo.sh` lo comprueba y lo firma con la clave de Alejo, que
   solo está en su equipo.
3. Ejecuta la orden que escribe al final. Pídele permiso antes: es público.

Si hay que cambiar código, hace falta una versión nueva (`scripts/release.sh`).

## Los tres arreglos más probables

**1. Cambiar la versión de butler.** Con `comprobar.py --sumas VERSIÓN` salen la
versión y las sumas SHA-256 que van en `itch.json` → `butler`. Después,
`pruebas/probar.sh`. La suma se exige solo para la versión probada: si la de una
versión ya publicada deja de coincidir, **no la cambies**, averigua por qué.

**2. Cambiar una dirección, un orden, un precio o una plataforma.** Están en
`itch.json`. Un orden nuevo sale con su nombre en inglés hasta que se le ponga
uno en `ui/itch.svelte.ts` (`ORDERS`).

**Los géneros no están ahí**, porque son más de 800: vienen en `etiquetas.json`,
del más usado al menos usado, y la app los vuelve a mirar cada 14 días en
`itch.io/tags` (`refresh_tags` en `web.rs`). Si esa página cambia, se corrigen
`marks` → `tags` y `tag`, y mientras tanto valen los que trae la app. Los que
tienen nombre traducido están en `GENRES`, en `ui/itch.svelte.ts`. Para rehacer
el archivo, guarda las páginas de `itch.io/tags` en una carpeta y ejecuta en
`src-tauri`: `LS_ETIQUETAS=carpeta cargo test etiquetas_nuevas -- --ignored`.

**3. Un método de butler ha cambiado de nombre o de parámetros.** Están todos
en `rust/mod.rs`, en llamadas `butler::call("Método", json!({…}))`. La referencia
oficial es <https://docs.itch.ovh/butlerd/master/>. Si añades o quitas uno,
cámbialo también en `itch.json` → `butler.methods`: es la lista que se comprueba
antes de aceptar un butler nuevo.

Para probar un cambio de `itch.json` sin compilar nada, pon solo lo que cambia
en `~/.config/linux-store/itch.json`. Se suma a lo que trae la app:

```json
{"butler": {"version": "15.33.0", "sha256": {"linux-amd64": "…"}}}
```

## Qué hay aquí

```
itch.json            direcciones, versión de butler, filtros: lo que cambia sin tocar código
etiquetas.json       todos los géneros de itch.io, por orden de uso
rust/
  mod.rs             los comandos que llama la interfaz; instalar, actualizar, quitar
  config.rs          lee itch.json y el del usuario
  problema.rs        qué ha fallado y cómo se dice (códigos de error de butler)
  web.rs             listas (RSS) y fichas (data.json + página), con copia guardada
  butler.rs          bajar butler, comprobarlo, arrancarlo y hablar con él (JSON-RPC)
  entrar.rs          entrar con el navegador (OAuth con PKCE)
  ventana.rs         la versión web: la página de itch.io en una ventana aparte
  archivo.rs         instalar un juego descargado ahí, sin butler
  juegos.rs          los juegos instalados y sus lanzadores del menú
  lanzar.sh          abre un juego aislado con bubblewrap; se copia al equipo del usuario
ui/
  itch.svelte.ts     tipos, llamadas al backend y estado
  Itch.svelte        la pestaña           GamePage.svelte  la ficha
  Card.svelte        una tarjeta          Setup.svelte     butler, cuenta, comprar e instalar
  Filters.svelte     plataformas y precio Tags.svelte      los géneros, con buscador
  Adult.svelte       pregunta por lo que es para adultos; AdultOptions.svelte, en Ajustes
  Notice.svelte      los avisos de fallo  Safe.svelte      si la interfaz falla, se queda aquí
  Games.svelte       en Instaladas        Updates.svelte   en Actualizaciones
  Options.svelte, Remove.svelte, Dialogs.svelte, actions.ts
publicar-arreglo.sh  firma itch.json para arreglar las apps ya instaladas
pruebas/
  comprobar.py       ¿sigue el servicio real como se espera? (en la app, lo mismo
                     en palabras sencillas: src-tauri/src/itchcheck.rs)
  probar.sh          instalar, abrir, actualizar y quitar con el butler real y un itch.io de mentira
  cortes.py          cerrar o matar la app a mitad de algo, y fallos al buscar por nombre
  interfaz.py        lo mismo, usando la app entera en una pantalla invisible
  itch_falso.py      el itch.io de mentira
  muestras/          trozos de respuestas reales, para los tests
```

## Cómo funciona

- **Mirar no necesita cuenta.** Las listas son los RSS públicos
  (`itch.io/games/…/platform-linux.xml?page=N`). La ficha sale de
  `autor.itch.io/juego/data.json`, que está documentado. La descripción, los
  archivos y la nota salen del HTML de la página: si cambia, la ficha se ve sin
  ellos, pero se puede seguir instalando.
- **Los filtros se suman.** Las etiquetas van en la dirección por orden
  alfabético: en otro orden, itch.io redirige y se pierde el número de página.
  Dos plataformas en la misma dirección significan «las dos a la vez», así que se
  pide una lista por plataforma y se mezclan (`mix`). itch.io no filtra por un
  precio máximo cualquiera: eso lo hace la app con lo que llega, y dice cuántos ha
  quitado. Los precios no se convierten de moneda.
- **Por nombre solo se busca con cuenta.** La página de búsqueda está vetada a los
  programas en su `robots.txt`, y `Search.Games` de butler solo mira los juegos que
  ya conoce este equipo. Con la sesión iniciada, la app pregunta a la API
  (`api` en `itch.json`, `/search/games`, `web::search`), que es lo que hacía
  butler. No está documentada: si falla o contesta otra cosa, se
  busca entre lo que conoce butler y por género, como sin cuenta, y se avisa. La
  clave se lee de la base de butler en cada búsqueda
  (`butler::session_key`), solo se manda a itch.io y no llega a la interfaz. Sin
  cuenta se busca por género y se ofrece la búsqueda de su web.
- **La nota y si es para adultos** no vienen en las listas (salvo la nota en
  «Mejor valorados»). La app lee el principio de la página de cada juego que se ve
  (`look` en `web.rs`), como mucho cada dos semanas, y lo guarda en
  `~/.cache/linux-store/itch/notas.json`. itch.io no filtra por nota: lo hace la
  app. Lo que es para adultos solo sale en sus listas si se pide una de las
  etiquetas de `adult_tags`; en la búsqueda y en la biblioteca se mira juego a
  juego y, mientras no se sabe, la portada sale tapada.
- **Lo de un autor** sale de su página pública (`https://AUTOR.itch.io/`), que
  trae los juegos en las mismas celdas que las listas (`of_author` en `web.rs`).
  Es una sola página, sin «Cargar más», y no dice cuáles son para adultos: se
  mira juego a juego.
- **Las listas guardadas salen al momento.** Con más de una hora y menos de dos
  días se enseñan y se ponen al día por detrás para la próxima vez (`meanwhile`).
- **Algunos géneros tienen otra dirección** (`genre-` en vez de `tag-`) e itch.io
  redirige sin el número de página: `get` lo vuelve a poner.
- **Lo de pago se compra en itch.io**, en el navegador. La app solo mira en la
  cuenta si ya es del usuario (`itch_own`): si no lo es, el botón dice «Comprar».
  Nunca ve ni pide datos de pago.
- **Instalar necesita cuenta**, también lo gratuito: lo exige butler, que es el
  instalador oficial. Se baja la primera vez, con permiso, a
  `~/.local/share/linux-store/itch/` (solo lo puede leer el usuario: ahí guarda
  butler la sesión). Se arranca cuando hace falta y se para a los dos minutos.
- **Abrir un juego no necesita nada de esto.** El menú llama a `lanzar.sh`, que
  no usa la app, ni butler, ni internet. Por eso lo instalado sigue abriendo
  aunque itch.io desaparezca.
- **Los juegos se abren aislados** con bubblewrap: ven el sistema en modo
  lectura, su carpeta y una carpeta personal propia (`datos/NÚMERO`), donde
  quedan las partidas. El usuario puede quitarlo en las opciones de cada juego.
- **Si las listas fallan, se enseña la última copia buena** con un aviso. Una
  respuesta cortada, vacía, enorme o que no acaba (45 s) cuenta como fallo y no
  pisa esa copia.
- **Lo que se corta a medias se sabe.** Mientras se instala o se actualiza, hay un
  archivo cogido en `a-medias/NÚMERO` (`Mark` en `juegos.rs`). Si la tienda se
  cierra de golpe se suelta: al abrirla, `tidy` quita lo de una instalación nueva,
  y un juego que ya estaba sale como «A medias» hasta que se actualiza.
- **La lista de juegos instalados no se pierde**: si el archivo se estropea, se
  usa el anterior, y una entrada que no se entiende se conserva tal cual
  (`src-tauri/src/keep.rs`).
- **Quitada en Ajustes, no usa internet**: tampoco busca versiones nuevas.
- **La ventana web no puede hablar con la app**: no es una ventana de Tauri. No
  guarda cookies ni historial y no sale de https.

## Reglas que no hay que romper

- Nunca un comando construido con texto de la web: argumentos sueltos, sin shell.
  `lanzar.sh` es siempre el mismo archivo y lee los datos línea a línea.
- Solo HTTPS con certificado válido. `config::local` permite HTTP para
  127.0.0.1 y nada más: es para las pruebas.
- Las claves y la sesión no se escriben en ningún registro ni pasan por la
  interfaz más allá del campo donde se escriben.
- Ningún error de aquí puede salir de aquí: en Rust, todo devuelve `Problem`; en
  la interfaz, todo va dentro de `Safe.svelte`.
- Sin firma, se avisa antes de instalar.
- Los textos se escriben en español dentro de `t("…")` o `tr!("…")` y se traducen
  en `src/locales/*.json`. `python3 scripts/i18n.py check` dice lo que falta.

## Entrar con el navegador

Está hecho, pero apagado: falta registrar la app en itch.io. Hay que entrar con
la cuenta de Alejo en <https://itch.io/user/settings/oauth-apps>, crear una
aplicación con la dirección de vuelta `http://127.0.0.1/itch` y poner su
«client ID» en `itch.json` → `oauth.client_id`. No es secreto. Mientras esté
vacío, solo se ofrece entrar con una clave de API. **Con una app registrada no se
ha probado nunca**: puede que itch.io exija un puerto fijo en la dirección de
vuelta; en ese caso, cambia `TcpListener::bind("127.0.0.1:0")` en `entrar.rs`.

## Probar un cambio

```bash
(cd src-tauri && cargo test --lib itch)          # formatos y errores, sin red
itch/pruebas/probar.sh                           # butler real + itch.io de mentira
npx tauri build --no-bundle
python3 itch/pruebas/interfaz.py src-tauri/target/release/linux-store capturas/
python3 itch/pruebas/cortes.py src-tauri/target/release/linux-store capturas/
```

Ninguna usa tu cuenta ni toca tu carpeta personal.

## Dónde se une con el resto de la app

`src-tauri/src/lib.rs` (el módulo y sus comandos), `commands.rs` (`cancel_job`),
`local.rs` (sus lanzadores no salen en «Tus apps»), `github/readme.rs`
(el intérprete de HTML, que se comparte, y la lista de servidores de imágenes),
`src/App.svelte` (la pestaña y los diálogos), `src/lib/store.svelte.ts` (atrás y
adelante, contador, tareas), `TitleBar.svelte`, `JobsPanel.svelte`,
`SettingsDialog.svelte`, `Installed.svelte` y `Updates.svelte`. En todos se busca
con `grep -rn itch src src-tauri/src`.

**Quitarla del todo:** añade `"itch"` a los valores de fábrica de `hidden` en
`src-tauri/src/settings.rs`. La pestaña desaparece, y los juegos ya instalados se
siguen abriendo y desinstalando desde Instaladas.
