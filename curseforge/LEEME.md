# CurseForge en Linux Store

**Provisional y apagada de fábrica.** El permiso está pedido, no concedido: la
app no lleva ninguna clave y no contacta con CurseForge hasta que cada persona
pone la suya en Ajustes. Todo está en esta carpeta porque depende de un servicio
de otros. Este documento es para quien tenga que arreglarla o quitarla, persona
o IA, sin conocer el resto del proyecto.

## Qué tiene que hacer Alejo cuando le respondan

1. **Preguntar lo que decide todo**, si la respuesta no lo aclara:
   - ¿Cuenta Linux Store como competencia? Sus condiciones prohíben usar la API
     para algo que compita con CurseForge, directa o indirectamente.
   - ¿Puede cada usuario poner su propia clave, o tiene que haber una sola a
     nombre de la app? La clave es personal y no se puede compartir, así que
     **no se puede meter en una app que se descarga cualquiera**.
   - ¿Vale guardar solo los números del proyecto y del archivo instalados? Es lo
     único que queda en el disco.
2. **Pedir la clave a su nombre** en <https://console.curseforge.com/>: hay que
   crear la cuenta y aceptar las condiciones en persona (piden mayoría de edad).
3. **Probarla de verdad**, que aún no se ha hecho: ponerla en Ajustes y ejecutar
   `python3 curseforge/pruebas/comprobar.py --mi-clave`.
4. **Si dicen que sí:** quitar «Provisional» de `ui/Options.svelte` y del aviso
   de `ui/Curseforge.svelte`. Encenderla para todos solo tiene sentido si
   autorizan una manera de hacerlo sin que cada uno tenga clave.
5. **Si dicen que no:** quitarla, como se explica al final.

## Qué dicen sus condiciones y cómo se cumplen

[Condiciones de la API](https://support.curseforge.com/en/support/solutions/articles/9000207405-curse-forge-3rd-party-api-terms-and-conditions),
leídas en diciembre de 2026.

| Piden | Aquí |
|---|---|
| No guardar datos obtenidos con la API | Ni listas, ni fichas, ni imágenes van al disco: solo están en memoria. Por eso, sin conexión no hay copia anterior que enseñar |
| No compartir la clave | No hay ninguna en el código. La del usuario está en un archivo que solo lee él y solo se envía a `*.curseforge.com` |
| Respetar a los autores | Sin `allowModDistribution: true` no se descarga: se abre su página. No se construyen direcciones de descarga a mano |
| No esconder quién llama | Se identifica como LinuxStore, sin intermediarios |
| No sobrecargar | Se obedece el «espera» (429) y las actualizaciones se piden todas juntas |

## Primero: qué se ha roto

```bash
python3 curseforge/pruebas/comprobar.py              # sin clave: direcciones y documentación
python3 curseforge/pruebas/comprobar.py --mi-clave   # además, el formato de cada respuesta
```

| Lo que dice la app | Qué significa | Dónde se arregla |
|---|---|---|
| Sin conexión con CurseForge | No hay internet, o han cambiado el dominio | `curseforge.json` → `api` |
| CurseForge no funciona ahora | Errores 5xx o 429 | Nada: se pasa solo |
| CurseForge ha cambiado | Contesta, pero con otro formato | `rust/api.rs`, o `paths` si es una dirección |
| La clave de CurseForge no vale | 401 o 403 | Nada: la clave está anulada o mal puesta |

El detalle, tal cual, está en «Detalles» dentro del aviso.

## Publicar un arreglo sin sacar otra versión

Vale para todo lo que está en `curseforge.json`. Funciona como el de itch.io
(`src-tauri/src/fixes.rs`): corrige el archivo, sube `revision`, ejecuta
`curseforge/publicar-arreglo.sh` y, con permiso de Alejo, la orden que escribe.
Las apps lo cogen solas, y solo si está firmado y es para esta tienda. Un arreglo
no puede mandar la clave fuera de `curseforge.com`.

Para probar un cambio sin compilar, pon solo lo que cambia en
`~/.config/linux-store/curseforge.json`.

## Cómo funciona

- **Descargar.** Se baja a un archivo temporal en la misma carpeta, se compara el
  tamaño y la suma SHA-1 que da la API y solo entonces se le pone su nombre. Sin
  suma no se descarga. No hay firma: se avisa.
- **Dónde.** La carpeta la elige la persona. Solo se propone la del juego si se
  reconoce sin dudas (`folders`: tiene que existir la carpeta y el archivo
  `proof`).
- **Actualizar.** Solo se ofrece un archivo más nuevo que sirva para lo mismo:
  todas las versiones y cargadores del que hay, y al menos igual de estable. Ante
  la duda, no se ofrece.
- **Quitar.** Va a la papelera. Funciona con la tienda apagada y sin internet.
- **Los `.zip` no se descomprimen**, y las dependencias se nombran pero no se
  descargan solas.

## Qué hay aquí

```
curseforge.json      direcciones, órdenes, servidores y carpetas: lo que cambia sin tocar código
rust/
  mod.rs             los comandos que llama la interfaz; instalar y actualizar
  config.rs          lee curseforge.json y el del usuario; guarda la clave
  api.rs             las consultas y lo que se saca de cada una
  instalados.rs      qué archivos se han puesto, y quitarlos
  problema.rs        qué ha fallado y cómo se dice
ui/
  curseforge.svelte.ts  tipos, llamadas y estado: lo único que se carga estando apagada
  Curseforge.svelte  la pestaña           ModPage.svelte   la ficha
  Install.svelte     dónde guardarlo      Notice.svelte    los avisos de fallo
  Installed.svelte   en Instaladas        Updates.svelte   en Actualizaciones
  Options.svelte     en Ajustes
publicar-arreglo.sh  firma curseforge.json para arreglar las apps ya instaladas
pruebas/
  comprobar.py       ¿sigue el servicio real como se espera?
  probar.sh          todo el recorrido y once maneras de fallar, con un CurseForge de mentira
  interfaz.py        lo mismo, usando la app entera en una pantalla invisible
  cf_falso.py        el CurseForge de mentira
```

## Reglas que no hay que romper

- Solo la API oficial. Nada de leer su web por detrás, ni claves de otros programas.
- Nunca se cambia ni se borra un archivo que no haya puesto la app, ni uno suyo
  que haya cambiado después.
- Apagada no usa internet ni carga su interfaz. `interfaz.py` lo comprueba.
- Nada de lo que da la API se escribe en el disco. Hay tests que lo miran.
- La clave no sale en registros ni en errores, y no vuelve a la interfaz.
- Ningún error sale de aquí: `Problem` en Rust y `src/components/Safe.svelte` en
  la interfaz.

## Probar un cambio

```bash
(cd src-tauri && cargo test --lib curseforge)
curseforge/pruebas/probar.sh
npx tauri build --no-bundle
python3 curseforge/pruebas/interfaz.py src-tauri/target/release/linux-store capturas/
```

## Quitarla del todo

Borra esta carpeta y lo que salga con `grep -rni "curseforge\|cf_\|\bcf\b" src
src-tauri/src scripts tsconfig.json`: el módulo y los comandos de `lib.rs`,
`cancel_job` en `commands.rs`, `media.rs`, `settings.rs`, y en la interfaz
`App`, `TitleBar`, `store`, `api`, `format`, `JobsPanel`, `SettingsDialog`,
`Installed` y `Updates`. Los archivos que la gente haya descargado son suyos y se
quedan donde están.
