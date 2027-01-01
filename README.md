# Tessera

Un escritorio completo para Windows 11 en un solo programa nativo: mosaico de
ventanas, escritorios, barra con tus programas, inicio, centro de control, notificaciones,
vista general de las ventanas, widgets y apariencia. Lo corriente se cambia con el botón
derecho; todo lo demás, en un archivo de texto que se aplica al guardar.

| Antes | En Tessera |
| --- | --- |
| GlazeWM, komorebi | Mosaico automático, nueve escritorios, reglas, atajos y animaciones |
| Rainmeter | Barra y widgets declarativos con datos del sistema o de tus programas |
| Windhawk | Vidrio, bordes, esquinas, barra de tareas propia y ajustes de Windows |
| Configuración rápida y notificaciones de Windows | Su centro de control, con el volumen de cada programa y los botones que elijas, y sus notificaciones, con el calendario debajo. Los de Windows siguen ahí |
| Administrador de tareas | El suyo, con las siete páginas del de Windows. Si quieres, ocupa su lugar; el de Windows sigue ahí y sale con Ctrl+Alt+Supr |
| Calculadora de Windows | La suya, con las mismas páginas menos la de moneda, porque Tessera no usa la red. Si quieres, ocupa su lugar |
| Bloc de notas de Windows | El suyo, con pestañas y corrector. Recuerda lo que no guardes y abre sin esperas archivos enormes. Con cuál se abren tus textos lo eliges en Windows |
| Fotos de Windows | Su visor, que se abre en un instante y no gasta nada mientras miras. Con cuál se abren tus fotos lo eliges en Windows |
| Explorador de archivos de Windows | El suyo, con pestañas, para lo de todos los días. Abre una carpeta en un instante y al cerrarlo no deja nada en la memoria. Si quieres, tus carpetas se abren con él; el de Windows sigue ahí |
| WinDirStat, WizTree | Su mapa del disco, que enseña qué ocupa cada carpeta y cada archivo |

## Qué no hace

Tessera no inyecta código en otros procesos. Por eso no puede cambiar por dentro
el Explorador, el menú Inicio o el menú contextual, como sí hacen algunos mods de
Windhawk. En su lugar pone los suyos: oculta la barra de Windows mientras está
abierto y la devuelve al salir.

Windows no deja que un programa normal mueva ventanas de administrador, como el
Administrador de tareas. Para incluirlas, activa «Colocar también los programas de
administrador» en el menú del icono de Tessera; Windows pedirá confirmación una vez.

Los lectores de pantalla, como el Narrador, todavía no leen lo que hay en sus ventanas.

## Uso

Tessera sustituye a la barra de tareas:

- **Izquierda:** inicio y escritorios. La rueda del ratón sobre los números cambia de
  escritorio, y un clic en el que ya estás enseña todas sus ventanas.
- **Centro:** programas anclados y abiertos. Clic para abrir, traer al frente o
  minimizar; botón central para otra ventana. Se cambian de sitio arrastrándolos, y los
  anclados se quedan en ese orden. Al dejar el ratón encima se ven sus
  ventanas en vivo, para elegir una o cerrarla. El que pide atención, por ejemplo por un
  mensaje nuevo, da unos botes y queda marcado hasta que vas a él.
- **Derecha:** la flecha abre los iconos de notificación, con sus clics y sus menús de
  siempre. El volumen abre el centro de control, y la fecha y la hora, las notificaciones y el
  calendario. Un punto en la hora dice que hay alguna sin ver.

El **botón derecho** da acciones rápidas en cada cosa:

- En un hueco de la barra: Administrador de tareas, mapa del disco, configuración, capturas,
  el mosaico y **Personalizar**: vidrio líquido o esmerilado y cuánto se transparenta,
  animaciones, colores, tamaño de la barra o que se esconda sola y vuelva al llevar el ratón al
  borde.
  Si pides vidrio y Windows no lo permite, ahí pone por qué y se activa con un clic. El
  líquido se esmerila donde pasa una ventana que arrastras, para que vaya fluida, y se aclara al
  soltarla. Mientras compartes o grabas la pantalla tú lo ves esmerilado, y en lo que se graba sale un
  fondo liso, para que el equipo no vaya más lento.
- En un programa: sus ventanas, abrirlo como administrador, abrir su carpeta, llevarlo a
  otro escritorio, sacarlo del mosaico, cerrarlo o terminarlo.
- En el inicio, las herramientas de Windows, como `Windows` + `X`. En el volumen y en la hora,
  sonido, notificaciones, red y fecha. En un escritorio, su disposición y sus ventanas.

La **vista general** (`Windows` + `Tab`) enseña todas las ventanas a la vez, en vivo y sin
taparse. Un clic va a una; arrastrándola a un escritorio de arriba se la lleva allí, y sobre
otra ventana, le cambia el sitio. La rueda pasa de un escritorio a otro.

El inicio tiene arriba lo que fijas y lo que más usas, y debajo todos los programas por
grupos: juegos (también los de Steam), internet, oficina, programación… Las
herramientas de Windows van aparte, plegadas al final. Un clic en un título pliega o
despliega su grupo. Con el botón derecho sobre un programa lo fijas, lo anclas a la
barra o lo llevas a otro grupo.

También basta con escribir: encuentra programas, páginas de Configuración y tus archivos por
su nombre, hace cuentas y, si no hay nada, busca en la web. Con el botón derecho sobre un
archivo abres su carpeta o copias su ruta.

El **centro de control** (`Windows` + `A`) tiene en botones la red, el Bluetooth, el modo oscuro, el
mosaico, la energía, la luz nocturna y las capturas, y debajo el brillo, el volumen y lo que suena. La
flecha de un botón da lo demás que se puede hacer con él, y la del volumen lleva al de cada programa,
a la salida de sonido y al micrófono. La rueda sube y baja el volumen o, con el puntero en su barra, el
brillo. Con el botón derecho en cualquiera se elige cuáles salen: hay dieciocho, también el modo avión,
proyectar, los subtítulos en directo y la VPN. Lo que tu equipo no tiene no sale. El brillo es el de los
monitores que dejan cambiarlo por su cable; el de la pantalla de un portátil, todavía no.

Las **notificaciones** (`Windows` + `N`) van juntas por programa, con la más nueva arriba, y debajo está el
calendario. Un clic en una abre su programa y la quita; su `×`, o `Supr`, la quita sin abrir nada. Windows
no deja llegar desde aquí al mensaje exacto ni contestarlo: para eso, el botón derecho tiene «Ver en
Windows». Si Windows no permite que los programas las lean, el panel lo dice y abre la página donde se
permite.

El **Administrador de tareas** tiene procesos, rendimiento, historial de aplicaciones,
programas de inicio, usuarios, detalles y servicios. En «Inicio» se apagan los programas que se abren
con Windows, también los de la Tienda. En las listas, un clic en una columna ordena por ella,
escribir filtra y el botón derecho da lo que se puede hacer con cada fila: finalizar,
prioridad, procesadores, arrancar o parar un servicio, cerrar una sesión… En «Procesos», el botón
derecho en los títulos elige qué columnas se ven: también la red y la tarjeta gráfica que usa cada
programa, su editor, su PID o su línea de comandos. `Ctrl` + `1`…`7` y `Ctrl` + `Tab` cambian de
página, `Supr` finaliza lo elegido y `F12` abre el de Windows.

El **explorador de archivos** (`Windows` + `E`) tiene pestañas, una lista o iconos con miniaturas, grupos y
columnas, y se maneja con las teclas del de Windows. En la barra de direcciones se escribe (`Ctrl` + `L`) y
completa los nombres. El inicio enseña tus carpetas ancladas, los archivos favoritos y los recientes, que
son los mismos que en el de Windows. Se copia, se pega y se arrastra con cualquier programa, `Ctrl` + `Z`
deshace, y lo que borras va a la Papelera. Con el botón derecho sale lo corriente; en «Más opciones», o con
`Mayús` y el botón derecho, el menú de Windows entero, con lo que añaden otros programas.

Al escribir en «Buscar aquí» (`Ctrl` + `F`) se filtra lo que se ve, y debajo va saliendo lo que hay con ese
nombre en las carpetas de dentro. Cada carpeta recuerda cómo la dejaste. La Papelera, «Este equipo», los
móviles y, con dos clics, los zip se abren con el de Windows.

`Espacio` enseña en grande lo que está elegido, sin abrir ningún programa: fotos, documentos PDF, textos, un
cuadro de los vídeos o lo que lleva dentro una carpeta. Con las flechas se pasa al siguiente. `Alt` + `P` pone
a la derecha un panel con sus datos: lo que mide una foto, lo que dura un vídeo, de quién es una canción.
`F2` con varios elegidos les cambia el nombre a todos, y donde se escriba `#` va un número. El botón derecho
también extrae y comprime en un zip, y en «Abrir con» están los programas que valen para ese archivo. Una
pestaña se puede arrastrar fuera para que salga en otra ventana, o a las pestañas de otra que ya esté abierta.

El **visor de fotos** abre lo que Windows sepa leer: JPEG, PNG, GIF, WebP, HEIC, AVIF, TIFF y las
de muchas cámaras. La rueda amplía hacia el puntero, arrastrar la mueve, dos clics la ponen a su
tamaño y las flechas pasan a la siguiente de la carpeta, en el orden del Explorador. `R` la gira,
`F11` la pone a pantalla completa, `Supr` la manda a la Papelera, y con el botón derecho se copia,
se imprime, se pone de fondo o se abre con otro programa. Nunca cambia el archivo: girar solo
cambia lo que ves.

El **mapa del disco** enseña qué ocupa el espacio. Cada carpeta y cada archivo es una caja, más
grande cuanto más ocupa y con un color según lo que sea. Se puede mirar mientras va leyendo. Un
clic entra en una carpeta, `Retroceso` sale de ella y `F5` la lee otra vez. En «Los más grandes»
(`Ctrl` + `Tab`) están los archivos que más ocupan de todo el disco. Con el botón derecho se abre
su carpeta, se copia su ruta o se manda a la Papelera, siempre con una pregunta antes. Si le
sueltas encima una carpeta, mira solo esa.

La **calculadora** tiene las páginas de la de Windows: estándar, científica, gráfica, programador,
cuentas con fechas y los conversores. La operación se ve entera mientras la escribes y se corrige
en cualquier sitio, y se calcula en el orden de siempre: 2 + 3 × 4 son 14. El historial (`Ctrl` +
`H`) y la memoria (`Ctrl` + `M` guarda) duran lo que la ventana abierta: lo que calculas no se
escribe en ningún archivo. `Alt` + `1`…`5` cambia de página y puedes tener varias abiertas.

En «Gráfica» se escriben hasta ocho funciones de x. Se arrastra para moverla, la rueda la acerca
hacia el puntero (con `Mayús`, solo a lo ancho), y al pasar por una curva se lee lo que vale. Un
botón cambia las teclas por la lista de sus puntos notables: cortes con los ejes, máximos, mínimos y
cruces con las demás. De la de Windows le faltan las desigualdades y las variables con un control
deslizante.

El **bloc de notas** tiene pestañas, y al abrirlo otra vez sigue ahí lo que no hayas guardado. Busca
y reemplaza (`Ctrl` + `F` y `Ctrl` + `H`), va a una línea (`Ctrl` + `G`), pone la fecha (`F5`) e
imprime con encabezado y pie. La rueda con `Ctrl` amplía. Al guardar conserva la codificación del
archivo y su manera de acabar las líneas; abajo se ven las dos y con un clic se cambian. Si otro
programa cambia el archivo que tienes abierto, te lo dice. Suelta archivos encima para abrirlos.

Lo mal escrito y lo repetido salen subrayados, y el botón derecho sobre una palabra da sugerencias, la
añade al diccionario o la omite. El corrector usa los diccionarios que ya hay en Windows, para los
idiomas de su configuración y sin que nada salga del equipo; con varios idiomas, una palabra está mal
si lo está en todos. En los archivos que son para programas está apagado, y si lo enciendes, en «Ver»,
es solo para ese. Del de Windows le faltan el texto con formato, la autocorrección y la inteligencia
artificial.

1. Descarga el zip de [Releases](https://github.com/Bacchi701/tessera/releases), extráelo
   en una carpeta fija y abre `tessera.exe`. Aparece un icono junto al reloj. Los
   ocho ejecutables tienen que quedar en la misma carpeta. No están firmados, así que
   Windows puede pedir confirmación la primera vez.
2. Para que arranque con Windows, marca «Iniciar con Windows» en el menú de ese icono.
3. Lo que no está en los menús se cambia con «Editar la configuración», en el mismo sitio.
   Se aplica al guardar.
4. Para actualizar, abre la versión nueva: cierra la que estaba y ocupa su lugar,
   también al arrancar con Windows. Si colocas programas de administrador y hay un ayudante
   nuevo, te ofrece cambiarlo; Windows pedirá confirmación.
5. Tessera te pregunta una vez si su Administrador de tareas, su calculadora y su explorador deben
   salir los abras desde donde los abras. Con el explorador, eso son las carpetas del escritorio, los
   accesos directos y el «Mostrar en la carpeta» de otros programas. Se cambia en su menú, con «Ocupar
   el lugar de las herramientas de Windows». En el menú Inicio de Windows siguen saliendo su
   calculadora y su explorador; en el de Tessera, con el botón derecho sobre los suyos se abren los de
   Windows.
6. Para abrir tus fotos o tus textos con Tessera, botón derecho en la barra, **Personalizar**, «Con
   qué se abren las fotos» o «Con qué se abren los textos». Se abre la pantalla de Windows, que es
   donde se elige, tipo por tipo. En el inicio de Tessera, «Bloc de notas» es el suyo; el de Windows
   se abre con el botón derecho sobre él, y al escribir `notepad` en Windows+R.

| Atajo | Acción |
| --- | --- |
| `Windows` | Inicio. Mantenida, enseña todos los atajos (también `Windows` + `F1`) |
| `Windows` + `Tab` | Todas las ventanas a la vista |
| `Alt` + `Tab` | Cambiar de ventana, con vistas en vivo |
| `Windows` + `A` | Centro de control |
| `Windows` + `N` | Notificaciones y calendario |
| `Windows` + `E` | Explorador de archivos de Tessera |
| `Windows` + `X` | Herramientas de Windows |
| `Ctrl` + `Mayús` + `Esc` | Administrador de tareas de Tessera |
| Tecla de la calculadora | Calculadora de Tessera |
| `Windows` + `1`…`9` | Abrir un programa de la barra; con `Mayús`, otra ventana suya |
| `Windows` + flechas | Mover la ventana por el mosaico; hacia arriba, hasta que ocupa todo |
| `Windows` + `Ctrl` + `←` `→` | Escritorio anterior o siguiente |
| `Alt` + `H` `J` `K` `L` | Ir a la ventana de al lado; con `Mayús`, mover la activa |
| `Alt` + `1`…`9` | Ir a un escritorio; con `Mayús`, llevar allí la ventana |
| `Alt` + `N` | Cambiar la disposición |
| `Alt` + `Mayús` + `Espacio` | Dentro o fuera del mosaico |
| `Alt` + `Mayús` + `P` | Mosaico sí o no |

También se puede arrastrar una ventana sobre otra para intercambiarlas y cambiar
el tamaño con el ratón; las demás se van acomodando mientras tanto.

## Dejar todo como estaba

En el menú de Tessera, «Salir y dejar Windows como estaba» muestra las ventanas ocultas,
devuelve la barra de tareas y los ajustes de Windows a sus valores originales y quita el
inicio automático, la tarea programada, el sitio de Tessera entre los programas de fotos y de textos
y, si los activaste, el ayudante de administrador y el reemplazo de las herramientas de Windows. Si
habías elegido Tessera para tus fotos o tus textos, Windows te preguntará con qué abrirlos. Después
solo queda borrar la carpeta. `tesserac restore` hace lo mismo desde una terminal, salvo quitar esos
dos, que piden permiso de administrador.

Lo que no hayas guardado en el bloc de notas está en `%LOCALAPPDATA%\Tessera\notas` y ahí se queda:
guárdalo antes de borrar esa carpeta.

Tessera es un único proceso. El Administrador de tareas, el explorador de archivos, la calculadora, el bloc
de notas, el visor de fotos y el mapa del disco son otros, solo mientras estén abiertos. El que busca tus
archivos está solo mientras buscas en el inicio, y el que le pregunta a Windows por el equipo y las
notificaciones, solo con uno de sus dos paneles abierto o, un instante, para saber si queda alguna sin ver.
Si Tessera se cierra de forma inesperada, Windows lo nota y devuelve las ventanas y la barra por sí solo: de
eso se ocupa una tarea del Programador de tareas, sin horario ni permisos de administrador, que Tessera crea
la primera vez que se abre.

## Documentación

- [Configuración](docs/configuracion.md)
- [Arquitectura, rendimiento y seguridad](docs/arquitectura.md)

## Créditos

- Las transiciones de ventanas y el vidrio siguen la técnica de
  [smooth](https://github.com/fursonek/smooth), en concreto de sus componentes con
  licencia MIT/Apache-2.0.
- Recibir los iconos de notificación y separar las herramientas de Windows se aprendió de
  [WinRust](https://github.com/HuhDept/WinRust) (MIT, © 2026 Lemxy). El Administrador de
  tareas, el visor de fotos, el mapa del disco, el bloc de notas, el centro de control y el explorador
  de archivos toman los suyos como referencia, sin copiar su código.
- La calculadora sigue las páginas, las medidas y el sitio de las teclas de la
  [de Windows](https://github.com/microsoft/calculator) (MIT, © Microsoft), también sin copiar su
  código.
- La corrección del color de las letras es la de
  [Windows Terminal](https://github.com/microsoft/terminal) (MIT, © Microsoft).

Los avisos de lo que lleva dentro están en [LICENCIAS.txt](LICENCIAS.txt).

## Compilar

```
cargo build --release
```

La lógica (`crates/core`) se prueba en cualquier sistema con
`cargo test -p tessera-core`. Las pruebas de los demás abren ventanas reales y necesitan una sesión
de Windows y los ejecutables ya compilados.
