# Linux Store

Tienda de aplicaciones para Linux: una sola interfaz para buscar, ver, instalar,
actualizar y desinstalar apps de los **repositorios oficiales de tu distro** y de
**Flathub**. La seguridad va primero. Tauri 2 + Rust + Svelte 5.

El plan y la arquitectura están en [PLAN.md](PLAN.md).

## Qué hace (1.1)

- **Explorar**: portada con la app del día, la selección de la semana, en
  tendencia (sin las apps mal valoradas) y novedades (listas de Flathub), populares, mejor valoradas y varias
  categorías. En «Todas» y en cada categoría está la lista completa, ordenable
  por popularidad, valoración o nombre. Si una app está en varias fuentes
  aparece una sola tarjeta, con prioridad para la instalada o, si no, para el
  repositorio nativo.
- **Buscar**: desde la barra de arriba; los resultados salen dentro de Explorar.
  Índice local SQLite FTS5, sin red, con prefijos. Por defecto muestra solo apps;
  los paquetes sueltos quedan a un clic.
- **Ficha**: categoría, descripción, versión, capturas, tamaño, licencia y fuente.
  Si la app está en varias fuentes, bajo el nombre salen todas como insignias:
  la elegida en color y las demás en gris, y un clic cambia qué se instala y qué
  reseñas se ven. Se abre primero la instalada y, si no, la mejor valorada. Si la app nativa no trae capturas (p. ej. Discord
  en Arch) se usan las de la misma app en Flathub, ya redimensionadas.
- La misma app en varias fuentes se agrupa por id AppStream o, si no coincide,
  por nombre único en Flathub más el nombre del paquete (`discord` ↔
  `com.discordapp.Discord`).
- **Reconoce lo que ya tienes**, aunque no traiga AppStream: los paquetes de
  repos de terceros (`brave-bin`, `vscodium` en CachyOS) y los instalados desde el
  AUR (`osu-lazer-bin`, `mocktail-bin`) se identifican por su `.desktop` y se unen
  a su app de Flathub (mismo id, mismo nombre o nombre que empieza igual, y solo
  si el paquete se parece al id). Salen como instalados, se pueden abrir y
  desinstalar; los del AUR no se actualizan desde aquí.
- **Valoraciones y reseñas** de ODRS (el servicio de GNOME Software y KDE
  Discover), por paquete: los votos de Flathub y los de la distro se guardan
  con ids distintos, así que se puede comparar cuál gusta más. Si los dos
  paquetes comparten id en ODRS, la ficha avisa de que los votos son comunes.
  Se pueden desactivar en ajustes.
- **Escribir reseñas** del paquete que tienes instalado, y borrarlas. Se firman
  con un identificador aleatorio guardado en `~/.local/share/linux-store/odrs.json`
  (permisos 600); leer reseñas no envía ningún identificador. Votar o denunciar
  reseñas no está: el servidor de ODRS aplica esos votos a otra reseña de la app.
- **Instalar**: un diálogo muestra antes de nada el origen, la versión, la firma
  (método y huella de la clave), el tamaño, las dependencias, los permisos (en
  Flatpak) y el comando exacto. En Flatpak se elige sistema o usuario, y el valor
  por defecto se puede cambiar.
- **Instaladas** y **Actualizaciones**, con progreso en vivo y registro de cada tarea.
  Las apps instaladas se pueden **abrir** desde la tienda (`flatpak run` o
  `gtk-launch` con su `.desktop`), y las tareas que aún esperan en la cola se
  pueden cancelar. Tus apps, los lanzadores que ya no abren nada y las de la tienda
  van en secciones plegables. Si el AppImage de un lanzador está en la papelera
  (también la de otro disco), se puede recuperar desde ahí; si existe una versión
  más nueva, se dice.
- **GitHub**: pestaña aparte para buscar proyectos o pegar su dirección. La portada
  sale de una lista de unos 2.000 proyectos con algo que instalar en Linux, que va
  dentro de la app (`src-tauri/data/github.jsonl`): filas de los más descargados,
  con más estrellas, en auge, que publican firma o recién actualizados; categorías;
  y filtros por lenguaje, por firma y por orden, sin gastar consultas a GitHub. Cada
  ficha enseña el icono de la app cuando lo hay (de Flathub o del README), los
  lenguajes con su porcentaje y los temas. La búsqueda en todo GitHub se pagina. Muestra el
  README y los archivos de la última versión (Releases) que sirven en este equipo, y
  dice por qué no sirven los demás. También reconoce los enlaces de descarga del
  README. Antes de instalar se revisa el archivo y tú decides: instalarlo, o solo
  guardarlo en Descargas. Un aviso recuerda que casi nada lleva firma. Los AppImage
  instalados así avisan en Actualizaciones cuando hay versión nueva. Ver
  [GitHub: la excepción](#github-la-excepción).
- **Atrás y adelante** con los botones laterales del ratón o Alt + flechas.
- **Se actualiza sola**: avisa de versiones nuevas publicadas en GitHub, comprueba
  su firma y se reinicia. Si está en una carpeta del sistema, da el comando. Ver
  [Publicar una versión](#publicar-una-versión).
- Barra de título propia con los botones en el mismo orden que KWin (`kwinrc`) o
  GNOME (`gsettings`), y arrastre y doble clic para maximizar.
- Paleta Material 3 de Caelestia (`~/.local/state/caelestia/scheme.json`), que
  cambia en vivo cuando cambias el esquema. El modo claro u oscuro sigue al sistema.

## Se adapta a la distro

| Familia (`/etc/os-release`) | Fuente nativa | Estado |
|---|---|---|
| Arch, CachyOS, EndeavourOS, Manjaro… | pacman (bases sync gzip o zstd + AppStream) | **probado en este equipo** |
| Debian, Ubuntu, Mint, Pop!_OS… | APT | tests con salidas de ejemplo, **sin probar en un sistema real** |
| Fedora, RHEL, Alma, Rocky… | DNF 4 y 5 | tests con salidas de ejemplo, **sin probar en un sistema real** |
| Cualquier otra | solo Flathub | — |

Flathub funciona en todas. Snap y AUR quedan para después del MVP.

## Seguridad

- **Sin shell.** Cada comando es una ruta absoluta (`/usr/bin/pacman`…) más un
  array de argumentos fijos, y lleva `--` antes del objetivo. Los nombres de
  paquete y los app-id se validan con reglas estrictas: un nombre que empiece por
  `-` o que contenga espacios, `;`, `$` o `/` se rechaza. El frontend solo
  manda `fuente + id`; el backend busca ese id en su propio índice.
- **Firmas.** Antes de planificar y otra vez justo antes de instalar, se comprueba
  la configuración de cada fuente. Si permite paquetes sin firma, la instalación
  se bloquea:
  - pacman: `SigLevel` debe exigir `Required` y no puede tener `Never`, `Optional` ni `TrustAll`.
  - APT: nada de `trusted=yes` ni `allow-insecure`, y `AllowUnauthenticated` desactivado.
  - DNF: `gpgcheck=1` en cada repositorio activo.
  - Flatpak: el remoto `flathub` debe apuntar a `https://dl.flathub.org/repo/`,
    con `gpg-verify` y `gpg-verify-summary` activos y con su keyring presente.
- **Root solo con polkit** (`pkexec`). Flatpak usa su propio polkit. La app nunca
  ve ni guarda contraseñas.
- **Red**: solo HTTPS con certificados verificados (rustls) y solo hacia
  `flathub.org`, `dl.flathub.org` y `odrs.gnome.org` (reseñas; leer no envía
  ningún identificador, publicar usa uno aleatorio local), más las releases de
  Linux Store en `github.com`. Lo que se baja de ahí solo se instala si está
  firmado con la clave que va dentro de la app. La pestaña GitHub añade otros
  servidores, solo cuando se usa o si hay algo instalado desde ella (abajo). Las imágenes pasan por el protocolo
  `media://` del backend, así que el WebView no hace peticiones a terceros. No hay
  cookies, telemetría ni cuentas, y la CSP lo impone.
- En Arch no hay actualizaciones parciales: solo «Actualizar todo» (`pacman -Syu`).

### GitHub: la excepción

Es el único sitio donde se puede instalar algo sin firma, porque casi ningún
proyecto firma sus archivos. Los paquetes que abres desde el disco siguen la regla
de siempre. A cambio:

- Solo se descarga lo que el backend ha encontrado en ese proyecto: el frontend no
  puede pedir una dirección cualquiera. Se rechazan las direcciones de la red local.
- El tipo se decide por el contenido, no por el nombre. Si no coinciden, no se instala.
- Se calcula el SHA-256 y se compara con el que publica GitHub. Si no coincide, el
  archivo se borra. Coincidir prueba que llegó entero, **no que sea seguro**.
- Si hay una firma o un certificado de origen en GitHub, se dice, pero no se comprueba:
  no hay una clave de confianza. Por eso siempre hay que marcar una casilla para
  instalar. Los paquetes se instalan con el gestor de la distro y `pkexec`.
- Las versiones nuevas de los AppImage solo se anuncian (una consulta al día por
  proyecto): cada una pasa por la misma revisión y la misma casilla. De dónde vino
  cada uno está apuntado en su lanzador (`X-LinuxStore-*`). La versión anterior va a
  la papelera. Los `.deb`, `.rpm` y demás paquetes no avisan.
- El README se convierte en bloques de texto: nunca llega HTML de fuera a la ventana.
  Sus imágenes se abren en el visor de la app y los bloques de código tienen un botón
  para copiarlos.
- Los iconos de la lista vienen de `raw.githubusercontent.com`,
  `avatars.githubusercontent.com` y `dl.flathub.org`, también por `media://`.

Ningún servicio certifica que un proyecto sea seguro. La ficha enseña lo que hay:

| Servicio | Qué se le envía | Qué dice |
|---|---|---|
| `api.github.com` | la búsqueda o el proyecto | archivado, copia de otro, muy nuevo o sin versiones recientes |
| `api.scorecard.dev` (OpenSSF) | el nombre del proyecto | nota de 0 a 10 de sus prácticas; no detecta malware |
| `hashlookup.circl.lu` (CIRCL) | el SHA-256 del archivo | si está en listas de malware; en ese caso no se instala |
| `flathub.org` | el id de la app | si la misma app está allí, firmada |

VirusTotal es solo un enlace que abre el navegador. Sin cuenta, GitHub permite 60
consultas por hora y 10 búsquedas por minuto; las respuestas se guardan una hora.

### Dependencias (revisadas)

| Crate | Para qué | Notas |
|---|---|---|
| tauri 2 | ventana + IPC | sin plugins (ni shell, ni fs, ni http) |
| serde, serde_json | IPC y JSON | — |
| rusqlite (bundled) | índice FTS5 | SQLite empaquetado, para tener FTS5 garantizado en cualquier distro |
| ureq 2 (rustls + webpki-roots) | HTTPS | síncrono y pequeño, sin hyper ni tokio propio |
| flate2 (miniz, Rust puro) | bases `.db` y AppStream `.gz` | — |
| ruzstd | bases `.db` con zstd (CachyOS) | decodificador en Rust puro |
| lzma-rust2 (solo `xz`) | AppImage y paquetes comprimidos con xz | Rust puro, sin `unsafe`; solo depende de `sha2`, que ya estaba |
| quick-xml | AppStream | — |
| base64, sha1_smol | leer firmas OpenPGP y huellas v4 | sin dependencias propias; solo se usan para mostrar la clave, nunca para verificar |
| minisign-verify | firma de las actualizaciones de la app | sin dependencias ni `unsafe`; el mismo que usa el actualizador de Tauri |
| gtk | saber cuándo el ratón sale de la ventana | ya viene con Tauri en Linux |

npm: `svelte`, `@tauri-apps/api` y, para desarrollo, `vite`, `@sveltejs/vite-plugin-svelte`,
`@tauri-apps/cli`, `svelte-check`, `typescript` y `@tsconfig/svelte`. Sin
librerías de interfaz, iconos ni animación: todo es Svelte y CSS.

## Comandos (los ejecutas tú)

Nada de esto usa sudo ni toca el sistema.

Desarrollo:

```bash
cd ~/Documentos/"Mis apps"/"Linux Store"; npm run tauri dev
```

Tests (Rust; incluyen la construcción de comandos y la verificación de fuentes):

```bash
cd ~/Documentos/"Mis apps"/"Linux Store"/src-tauri; cargo test
```

Pruebas de solo lectura contra tu sistema real (catálogo, firmas y plan de instalación de gimp):

```bash
cd ~/Documentos/"Mis apps"/"Linux Store"/src-tauri; cargo test -- --ignored --nocapture sistema_real
```

Binario optimizado:

```bash
cd ~/Documentos/"Mis apps"/"Linux Store"; npx tauri build --no-bundle
```

Instalarla solo para tu usuario (en `~/.local`, sin root):

```bash
cd ~/Documentos/"Mis apps"/"Linux Store"; install -Dm755 src-tauri/target/release/linux-store ~/.local/bin/linux-store; install -Dm644 packaging/linux-store.desktop ~/.local/share/applications/linux-store.desktop; install -Dm644 src-tauri/icons/128x128.png ~/.local/share/icons/hicolor/128x128/apps/linux-store.png
```

### Publicar una versión

```bash
scripts/release.sh 1.2.0 "Qué cambia en esta versión"
```

Antes, refresca la lista de proyectos de la pestaña GitHub (usa tu sesión de `gh`,
solo lectura, unos 13 minutos):

```bash
python3 scripts/github-catalog.py
```

`release.sh` compila, firma, comprueba la firma y publica en `Amariless/Linux-Store-releases`.
Las apps ya instaladas avisan al abrirse (y cada 6 horas) y se actualizan desde
dentro. La clave privada está en `~/.tauri/linux-store-updater.key`: **guarda una
copia**, porque sin ella las apps instaladas no aceptarán versiones nuevas.

### Paquetes que usa (ya los tienes en CachyOS)

`webkit2gtk-4.1`, `flatpak`, `polkit` con un agente de polkit en ejecución (el de
KDE o el de Caelestia) y `pacman-contrib` (aporta `checkupdates`, que consulta
actualizaciones sin tocar las bases del sistema). En Debian/Ubuntu harían falta
`libwebkit2gtk-4.1-0` y `policykit-1`; en Fedora, `webkit2gtk4.1` y `polkit`.

### Si la ventana no abre

Con NVIDIA en Wayland, WebKitGTK falla con «Error 71». La app desactiva sola la
sincronización explícita de NVIDIA, como hace Sonora. Si aun así falla, prueba el
modo compatible:

```bash
LINUX_STORE_SAFE_RENDER=1 linux-store
```

En ese modo la ventana es opaca y sin esquinas redondeadas: con la ventana
transparente, WebKitGTK 2.54 sin DMA-BUF solo repinta lo que cambia.

Si no se abre nada en absoluto, mira si falta alguna librería:

```bash
ldd linux-store | grep "not found"
```

Suele pasar si `webkit2gtk-4.1` está fijado en `IgnorePkg` y otra librería cambia
de versión (Arch no admite actualizaciones parciales). Quita el bloqueo y
actualiza con `sudo pacman -Syu`.

## Créditos

Icono: emoji «package» de Twemoji, © Twitter, Inc. y otros colaboradores,
CC BY 4.0. Detalles en [CREDITS.md](CREDITS.md).

## Datos locales

- `~/.cache/linux-store/index.sqlite`: índice. Es solo una caché: se puede borrar.
- `~/.cache/linux-store/media/`: caché de iconos y capturas. Se limpia sola: como
  mucho 400 MB, y lo que no se usa en 90 días se borra.
- `~/.config/linux-store/settings.json`: preferencias (instalación de Flatpak por defecto, reseñas).
- `~/.local/share/linux-store/odrs.json`: identificador para tus reseñas.

## Limitaciones conocidas

- APT y DNF no se han probado en un sistema real todavía.
- Debian y Ubuntu publican AppStream en YAML (DEP-11), que aún no se lee. Las apps
  nativas salen sin icono ni capturas; las de Flathub, bien.
- En DNF las apps sin AppStream no se reconocen por su `.desktop` (pacman y APT sí).
- En DNF el diálogo no lista las dependencias antes de instalar; se ven en el
  registro de la tarea.
- «Actualizar todo» en APT son dos pasos (`update` + `upgrade`), así que polkit
  puede pedir la contraseña dos veces. Con un helper y su propia política polkit
  sería una sola.
- Una tarea en marcha se puede parar en pacman y Flatpak, siempre de forma
  ordenada. pacman recibe Ctrl+C (con `pkexec kill -s INT`, porque corre como
  root): si estaba descargando no cambia ningún programa; si estaba instalando, termina el
  paquete en curso y para, sin los ganchos finales. Flatpak aplica cada app de
  forma atómica. En APT y DNF solo se pueden quitar las tareas que esperan en la
  cola.
- Las webs de las apps se muestran como texto: no se abren enlaces externos.
