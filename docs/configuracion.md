# Configuración

El archivo está en `%APPDATA%\Tessera\tessera.toml`. Se crea la primera vez y se
vuelve a leer cada vez que lo guardas. Si tiene un error, Tessera avisa, indica
dónde está y conserva la configuración anterior. `tesserac check` lo valida sin
aplicarlo. Si nunca lo cambiaste, una versión nueva lo renueva y guarda el anterior
al lado, con su número de versión.

Lo que se cambia desde los menús se escribe en este mismo archivo, solo en el valor que toca:
los comentarios y el resto se quedan como estén.

Con `enabled = false` en `[animations]` todo cambia de golpe: ventanas, barra y paneles.
Esa opción es la que manda; «Efectos de animación» de Windows no influye en Tessera.

## Secciones

| Sección | Opciones |
| --- | --- |
| `[general]` | `language`: `es` o `en`, para los nombres de días y meses |
| `[theme]` | `font`, `font_size`, `colors`. Los colores se usan después como `$nombre` |
| `[tiling]` | `enabled`, `layout`, `gap_inner`, `gap_outer`, `main_ratio` |
| `[animations]` | `enabled`, `duration_ms` (0 a 1000), `easing` |
| `[glass]` | `enabled`; `style`: `liquid` (claro, con bordes que doblan lo de detrás) o `frosted` (esmerilado); `bar` y `panels`: cuánto tapa el color del tema lo que hay detrás, de 0 a 1, y en el líquido la mitad; `saturation` (0 a 3). Sin efecto con el ahorro de energía, con «Efectos de transparencia» de Windows apagados o en un escritorio remoto |
| `[borders]` | `enabled`, `active`, `inactive`, `corners`: `default`, `round`, `small`, `square` |
| `[opacity]` | `enabled`, `inactive` (0.2 a 1) |
| `[performance]` | `pause_fullscreen`, `sample_ms`: cada cuánto se leen CPU, RAM, etc. |
| `[taskbar]` | `hide`: oculta la barra de Windows mientras Tessera esté abierto. `icons`: enseña los iconos de notificación en un panel propio; con `false`, la flecha muestra un momento la barra de Windows |
| `[keyboard]` | `win`: la tecla Windows abre el inicio; `alt_tab`: Alt+Tab de Tessera; `win_shortcuts`: los atajos de abajo con la tecla Windows; `hold_for_help`: mantenerla pulsada enseña todos los atajos |
| `[tools]` | `task_manager`: Ctrl+Mayús+Esc, los menús y el inicio abren el Administrador de tareas de Tessera; con `false`, el de Windows. `calculator`: lo mismo con la calculadora y su tecla. `explorer`: lo mismo con el explorador de archivos y Windows+E. Los tres valen también fuera de Tessera si has activado «Ocupar el lugar de las herramientas de Windows» en su menú. `photos`: el visor de fotos de Tessera sale en la lista de Windows de los programas que las abren; con cuál se abren se elige allí. `notepad`: lo mismo con el bloc de notas y los archivos de texto, y además es el que abre el inicio de Tessera |
| `[launcher]` | `web`: dirección del buscador, con `{}` donde va el texto; `files`: buscar también tus archivos por su nombre |
| `[controls]` | `tiles`: los botones del centro de control, en su orden (la lista está más abajo). `brightness`: la barra del brillo, en los monitores que lo dejan cambiar por su cable |
| `[notices]` | `dot`: un punto en la hora cuando hay notificaciones sin ver |
| `[system]` | `dark_mode`, `transparency`, `taskbar_align`, `show_extensions`, `show_hidden_files`, `clock_seconds`, `wallpaper` |

Lo que no pongas en `[system]` no se toca. Si quitas una opción que habías puesto,
vuelve el valor que tenía Windows antes.

Disposiciones: `dwindle`, `master`, `columns`, `rows`, `grid`, `monocle`.

Curvas: `spring` (de serie; conserva la velocidad si cambia el destino), `linear`, `out-cubic`, `out-expo`, `in-out-cubic`.

### Los botones del centro de control

```toml
[controls]
tiles = ["network", "bluetooth", "dark", "tiling", "energy", "night", "capture", "taskbar"]
```

Esos son los de serie. También se eligen con el botón derecho sobre cualquiera. Los que tu equipo no
tiene no salen, aunque estén en la lista.

| Nombre | Qué hace |
| --- | --- |
| `network` | Dice por dónde llega internet y abre las redes disponibles |
| `wifi`, `bluetooth`, `airplane` | Encienden y apagan el Wi-Fi, el Bluetooth y el modo avión |
| `dark`, `night` | Modo oscuro y luz nocturna |
| `tiling` | El mosaico de ventanas |
| `energy` | El modo de energía. Windows solo le hace caso con el plan «Equilibrado», y con otro no sale |
| `capture` | Captura la pantalla |
| `taskbar` | Enseña un momento la barra de Windows. Sale si Tessera la esconde |
| `project`, `cast` | Qué se ve en cada pantalla, y las pantallas inalámbricas |
| `captions`, `accessibility` | Subtítulos en directo; lupa, narrador y teclado en pantalla |
| `quiet`, `hotspot`, `sharing`, `vpn` | Abren su página de Configuración: «No molestar», la zona Wi-Fi, el uso compartido y la VPN |

### Qué archivos encuentra el inicio

Los que Windows tiene en su índice, que de serie son los de tus carpetas de usuario. Para que
mire en otra carpeta o en otro disco, añádelo en sus opciones: `Windows` + `R` y
`control srchadmin.dll`.

Si el inicio dice que la búsqueda de Windows está apagada, se enciende en Servicios: en
«Windows Search», «Tipo de inicio» en «Automático (inicio retrasado)», y después «Iniciar». La
primera vez tarda un rato en saber qué archivos tienes.

### Quitar a mano el reemplazo de las herramientas de Windows

Se quita en el menú de Tessera. Si no puedes abrirla, en una terminal de administrador:

```
reg delete "HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\taskmgr.exe" /v Debugger /f
reg delete "HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\calc.exe" /v UseFilter /f
```

Lo que quede debajo de `calc.exe`, `tessera-1` y `tessera-2`, ya no hace nada.

## Atajos

```toml
[keys]
"alt+enter" = "exec wt.exe"
"alt+shift+s" = "open ms-settings:"
```

Teclas: letras, números, `f1`–`f24`, `enter`, `space`, `tab`, `esc`, flechas
(`left`…), `home`, `end`, `pageup`, `pagedown`, `insert`, `delete`, `backspace`,
`plus`, `minus`, `comma`, `period`. Hace falta `alt`, `ctrl` o `win`, salvo en las
teclas de función.

Con `win_shortcuts = true`, los que en Windows son cosa de su barra los hace Tessera. Si
pones uno de ellos en `[keys]`, manda el tuyo:

| Atajo | Comando |
| --- | --- |
| `win+tab` | `toggle overview` |
| `win+s`, `win+q` | `toggle launcher` |
| `win+a`, `win+n` | `toggle controls`, `toggle notices` |
| `win+b`, `win+x`, `win+f1` | `toggle tray`, `toggle menu`, `toggle keys` |
| `win+1`…`9`, `win+shift+1`…`9` | `app 1`…`9`, `app new 1`…`9` |
| `win+left\|right\|up\|down` | `snap left\|right\|up\|down` |
| `win+ctrl+left\|right` | `workspace prev\|next` |

El resto de combinaciones con la tecla Windows sigue igual.

## Comandos

Valen en atajos, en `on_click` y, salvo `exec`, `open`, `power` y `app`, en `tesserac`.

| Comando | Efecto |
| --- | --- |
| `focus left\|right\|up\|down\|next\|prev` | Cambia el foco |
| `focus monitor next\|prev` | Pasa a otro monitor |
| `move left\|right\|up\|down` | Mueve la ventana |
| `snap left\|right\|up\|down` | La mueve y, si no queda sitio, la amplía hacia arriba o la minimiza hacia abajo |
| `workspace 1`…`9`, `workspace next\|prev` | Va a un escritorio |
| `send 1`…`9`, `send monitor next\|prev` | Envía la ventana |
| `layout <nombre>\|next` | Cambia la disposición |
| `toggle float\|monocle\|pause\|bar\|widgets` | Alterna |
| `toggle launcher\|controls\|notices\|tray\|keys` | Abre o cierra el inicio, el centro de control, las notificaciones con el calendario, los iconos de notificación o la hoja de atajos |
| `toggle overview` | Todas las ventanas a la vista |
| `toggle menu` | Menú con las herramientas de Windows |
| `toggle taskbar` | Muestra un momento la barra de Windows |
| `toggle dark` | Modo claro u oscuro de Windows |
| `app 1`…`99`, `app new 1`…`99` | Programa de la barra, por posición, u otra ventana suya |
| `power lock\|sleep\|restart\|shutdown\|signout` | Equipo |
| `resize <-50 a 50>`, `balance`, `swap main` | Ajusta el reparto |
| `close`, `retile`, `reload`, `quit` | |
| `volume <-100 a 100>`, `volume mute` | Volumen |
| `media play\|next\|prev` | Reproducción |
| `exec <programa> <argumentos>` | Abre un programa directamente, sin `cmd` |
| `open <archivo o dirección>` | Abre con la aplicación asociada |

## Reglas

```toml
[[rule]]
exe = "Spotify.exe"     # también class y title; admiten *
workspace = 9
opacity = 0.95
float = false
# ignore = true         # no tocar la ventana
```

Si coinciden varias reglas, manda la última.

## Barra

`[[bar]]` admite `position`, `monitor`, `scale`, `height`, `margin`, `radius`, `padding`,
`gap`, `background` y las listas `left`, `center` y `right`. Puedes poner varias. `scale`
agranda o encoge la barra con todo lo que lleva dentro, de 0.5 a 2. Con `islands = true`
cada lista lleva su propio fondo y entre ellas se ve el escritorio. Con `autohide = true` la
barra se esconde sola, deja su sitio a las ventanas y vuelve al llevar el ratón a su borde.

En una fila que abre el centro de control y lleva la hora, como la de la barra de serie, la hora abre
las notificaciones. Si prefieres otra cosa, pon un `on_click` en cualquiera de sus elementos y cada uno
hará solo lo que diga el suyo o, si no tiene, lo que diga la fila.

## Widgets

`[[widget]]` admite `name`, `enabled`, `monitor`, `layer` (`desktop` detrás de las
ventanas, `top` delante), `anchor`, `x`, `y`, `width`, `height`, `background`,
`radius`, `padding`, `gap` y `children`. El widget `sistema` viene de ejemplo:
cámbialo a `enabled = true`.

Elementos:

| `type` | Opciones propias |
| --- | --- |
| `text` | `text`, `font`, `size`, `weight`, `align` |
| `gauge` | `value`, `max`, `track` |
| `ring` | `value`, `max`, `track`, `thickness` |
| `graph` | `value`, `max` |
| `workspaces` | `accent` |
| `icon` | `icon`, `size`: `start` `search` `settings` `controls` `volume` `power` `lock` `up` `down` `play` `music` `network` `wifi` `folder` `bell` `calendar` `window` `web` `moon` `dark` `layout` `taskbar` |
| `apps` | `size`, `accent`: programas anclados y abiertos |
| `row`, `column` | `children`, `gap` |
| `spacer` | Empuja lo que sigue hacia el otro extremo |

Todos admiten `color`, `background`, `width`, `height`, `padding`, `radius` y
`on_click`.

## Datos

En los textos van entre llaves: `"CPU {cpu}%"`. Para escribir una llave, `{{`.

| Dato | Contenido |
| --- | --- |
| `{time:%H:%M}` | Hora y fecha: `%H %I %M %S %p %d %e %m %y %Y %a %A %b %B` |
| `{cpu}` `{ram}` `{disk:C}` `{battery}` `{volume}` | Porcentajes; valen en `value` |
| `{net_down}` `{net_up}` | Red; valen en `value` |
| `{ram_used}` `{ram_total}` | En GB |
| `{uptime}` `{title}` `{workspace}` `{layout}` | |
| `{custom:nombre}` | Primera línea que escriba uno de tus programas |

Usar `%S` hace que Tessera despierte cada segundo en vez de cada minuto.

```toml
[[source]]
name = "gpu"
command = ["nvidia-smi", "--query-gpu=temperature.gpu", "--format=csv,noheader"]
interval_s = 10
```
