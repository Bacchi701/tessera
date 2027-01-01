# Arquitectura

```
crates/core   Lógica pura: disposición, escritorios, configuración, widgets y dibujo.
              Sin Windows y sin código unsafe. Se prueba en cualquier sistema.
crates/app    Capa de Windows. Produce tessera.exe y tesserac.exe.
crates/tareas El Administrador de tareas. Produce tessera-tareas.exe con las dos primeras.
crates/fotos  El visor de fotos. Produce tessera-fotos.exe, también con ellas.
crates/disco  El mapa del disco. Produce tessera-disco.exe, igual.
crates/calculadora
              La calculadora. Produce tessera-calculadora.exe, igual.
crates/notas  El bloc de notas. Produce tessera-notas.exe, igual.
crates/explorador
              El explorador de archivos. Produce tessera-explorador.exe, igual.
```

`core` decide y `app` ejecuta. Los eventos de Windows solo se encolan; el hilo
principal los procesa de uno en uno, actualiza el modelo y aplica la diferencia.

| Hilo | Cuándo despierta |
| --- | --- |
| Principal | Eventos de ventanas, atajos, notificaciones que llegan, cambios en la configuración y temporizadores |
| Animador | Solo mientras algo se mueve |
| Teclas | Con cada pulsación, si `[keyboard]` lo pide; nunca durante un juego |
| Iconos de notificación | Cuando un programa cambia el suyo |
| Canal de control | Cuando `tesserac` se conecta |

Tessera es un solo proceso. Lo que gasta mucha memoria o carga bibliotecas que no hacen
falta después va en otro aparte, el mismo ejecutable con otra orden, que hace una cosa y
termina:

| Proceso | Vida |
| --- | --- |
| Índice de programas e iconos | Un par de segundos cuando cambian los programas instalados |
| Preguntas a Windows | Con el centro de control o las notificaciones abiertos, y un instante después de llegar una |
| Abrir un programa | Hasta que enseña su ventana, tres segundos como mucho. Windows carga para ello decenas de bibliotecas, que así no se quedan en Tessera ni detienen su dibujo |
| Buscar archivos | Desde la segunda letra que escribes en el inicio hasta que lo cierras. Es quien pregunta al índice de Windows |
| Repaso | Un instante después de que Tessera termine, para devolver lo que hubiera quedado a medias |
| Administrador de tareas | Mientras su ventana esté abierta. Es otro ejecutable, `tessera-tareas.exe` |
| Historial de aplicaciones | Un instante, al abrir esa página del Administrador de tareas |
| Visor de fotos | Mientras su ventana esté abierta, uno por ventana. Es otro ejecutable, `tessera-fotos.exe` |
| Encargos del visor | Lo que dure borrar, imprimir, poner de fondo, elegir otra foto o abrirla con otro programa |
| Mapa del disco | Mientras su ventana esté abierta. Es otro ejecutable, `tessera-disco.exe` |
| Encargo del mapa | Lo que dure mandar algo a la Papelera |
| Calculadora | Mientras su ventana esté abierta, uno por ventana. Es otro ejecutable, `tessera-calculadora.exe` |
| Bloc de notas | Mientras su ventana esté abierta, uno por ventana. Es otro ejecutable, `tessera-notas.exe` |
| Preguntas del bloc de notas | Lo que dure la ventana de Windows que las hace: abrir, guardar, elegir la letra, configurar la página o imprimir |
| Explorador de archivos | Mientras su ventana esté abierta, uno por ventana. Es otro ejecutable, `tessera-explorador.exe` |
| Iconos, miniaturas, vista rápida y datos del explorador | Mientras falten y unos segundos más |
| Encargos del explorador | Lo que dure copiar, comprimir, extraer, mandar a la Papelera o abrir un archivo. Acaba aunque se cierre la ventana |
| Menús de Windows en el explorador | Mientras estén a la vista ellos, las propiedades o «Compartir», y tres segundos más |
| Puente a las herramientas de Windows | Opcional. Un instante, al abrir una. Con una carpeta, dos segundos, por si quien la abre quiere enseñar algo de ella |
| Ayudante de administrador | Opcional. Lo que tarda en colocar una ventana de administrador, o mientras tenga alguna oculta |

Del repaso se encarga el Programador de tareas de Windows (`guard.rs`). Al abrir
`tessera.exe`, este deja al día una tarea del usuario, sin horario ni permisos de
administrador, le pide que se ejecute y termina. La tarea tiene dos acciones: la primera es
Tessera y la segunda, el repaso, que Windows lanza en cuanto la primera acaba por el motivo
que sea. Así no hace falta ningún proceso vigilando. Donde no se pueda usar una tarea vigila
uno dormido, de menos de 1 MB.

## Rendimiento

- **Reposo.** No hay sondeo. Los temporizadores existen solo si un widget visible
  muestra algo que cambia, y Windows puede agruparlos con otros.
- **Animaciones.** Las ventanas reales se colocan una sola vez, tapadas por un
  «escenario»: una ventana de DirectComposition con miniaturas vivas de cada una, que
  el compositor de Windows mueve por su cuenta a la frecuencia del monitor. Mover o
  redimensionar las ventanas de verdad en cada cuadro obligaría a cada programa a
  redibujarse. El escenario tarda uno o dos cuadros en verse, y quien lo espera antes de
  colocarlas es el animador: la barra no se detiene. A la ventana que crece le falta un
  trozo hasta que su programa vuelve a pintar; por debajo lleva otra imagen suya, estirada,
  para que por ahí no se vea el escritorio. Si el sistema no permite nada de esto, se anima
  solo la posición.
- **Programas de la barra.** Se llevan de un sitio a otro con el ratón (`carry.rs`,
  `core/rank.rs`). Se dibuja solo cuando el ratón se mueve o alguno se está apartando, y el
  orden se guarda una vez, al soltar.
- **Vista general.** Usa el mismo escenario: las ventanas de verdad no se mueven ni cambian
  de tamaño, lo que encoge son sus imágenes. Abierta y quieta no gasta nada.
- **Vidrio.** Detrás de la barra y de los paneles va una ventana que solo enseña lo que hay
  debajo (`glass.rs`). Lo calcula el compositor de Windows en la tarjeta gráfica; Tessera le
  da la forma una vez. No crea un dispositivo de GPU propio. Con el ahorro de energía, sin
  transparencia en Windows o sin tarjeta gráfica, el fondo es liso; también mientras el
  compositor se reinicia, y luego el vidrio vuelve solo.
  - El **líquido** parte de la imagen viva del escritorio y de las ventanas que de verdad
    quedan detrás (`behind.rs`), como las de las vistas previas. En los bordes entra también,
    encogido, lo que hay más allá (`core/lens.rs`), y por eso doblan como una lente; junto al
    borde de la pantalla no hay más allá y no doblan. Encima, un desenfoque corto, que se
    apaga hacia el canto para que se vea cómo dobla, y una curva que baja lo muy claro para
    que se lea. Las letras de color tenue se aclaran a medias por lo mismo. Las imágenes
    siguen solas a lo que pinta cada programa; dónde está cada ventana se lo dice Tessera
    cuando Windows avisa de un cambio. En la vista general, donde las de verdad quedan
    tapadas, cuenta lo que se ve en ella (`Scene`), y la que se arrastra en cada cuadro. Sin
    ningún vidrio a la vista, como en un juego, se sueltan. No se captura la pantalla: los
    puntos no llegan a este programa.
  - Lo que cuesta no se ve en Tessera sino en `dwm.exe`. Por eso las imágenes van sueltas y no
    en la única que Windows ofrece de toda la pantalla, que obliga a rehacer el vidrio con
    cualquier aviso, y por eso todo se junta antes de desenfocar: una imagen usada a varios
    tamaños se calcula entera para cada uno. Quieto lo de detrás, no trabaja nadie; lo
    comprueba `tests/vidrio.rs`.
  - Una ventana que solo está al lado del vidrio, sin llegar a quedar detrás, no entra en él,
    aunque el canto doble lo que hay hasta 30 puntos más allá: ahí se ve el escritorio. Si no, con
    las ventanas repartidas por la pantalla, un vídeo o una llamada en la de al lado lo rehacía
    entero en cada cuadro, y componer la pantalla costaba veinte veces más.
  - Mientras se arrastra o se estira una ventana, los vidrios que toca, y el suyo si es de un
    programa propio, dejan las imágenes vivas y enseñan el desenfoque de Windows con la misma
    luz: parte de lo que el compositor ya tiene en la pantalla y cuesta lo mismo haya lo que
    haya detrás. Con las imágenes vivas dibujaba en cada cuadro todas las ventanas de debajo, y
    el bloc de notas encima de la calculadora cambiaba de sitio 9 veces por segundo donde otra
    ventana lo hacía 55. Al soltarla se mira una vez y vuelve el claro. Por lo mismo ningún
    vidrio enseña el de otro programa: calcularía también los que ese tiene debajo. Lo
    comprueba `tests/vidrio_al_arrastrar.rs`.
  - Mientras alguien captura la pantalla entera, como al compartirla en una llamada, Windows la
    dibuja otra vez para él en cada cuadro, sin aprovechar nada del anterior: basta con mover el
    ratón para que rehaga todo el vidrio. Con una ventana propia delante le costaba de dos a tres
    veces y media lo que sin vidrio. Por eso, mientras dura, el vidrio se queda en la pantalla y fuera de
    la captura (`WDA_EXCLUDEFROMCAPTURE`), y ahí sale en su lugar una ventana lisa que lleva
    justo debajo: quien mira ve los programas de Tessera como si no hubiera vidrio, y quien
    comparte no nota nada. Que alguien captura se sabe porque arranca el servicio de Windows que
    lo atiende, `CaptureService` (`captures.rs`); avisa Windows, y no se sabe quién ni qué. Sigue
    en marcha mientras un programa se guarde lo que usó para capturar, aunque ya no capture, así
    que de él no depende nada de lo que se ve en la pantalla. Lo comprueba `tests/captura.rs`.
  - Un panel o un menú que se abre se desliza hasta su sitio, y desde el primer cuadro su vidrio
    enseña lo que tendrá detrás al quedarse quieto. Si siguiera al panel, el compositor
    tendría que calcular la lente entera en cada cuadro, justo cuando más trabajo hay.
  - Los programas propios (`frame.rs`) solo le piden a Windows que avise de la ventana que pasa
    delante y de la que se arrastra. De la que se abre por detrás o se cierra ella sola no se
    enteran, y por eso miran de vez en cuando: al segundo de un cambio y, mientras todo siga
    igual, a los dos y luego cada cuatro. Es casi lo único que gastan quietos.
  - Usa funciones de Windows sin documentar. Si faltan o fallan se usa el **esmerilado**, el
    desenfoque que Windows ofrece a los programas. Por si en alguna edición cerraran el
    programa, se apunta antes de usarlas (`vidrio.json`) y se borra al verlo puesto: con dos
    arranques fallidos se queda el esmerilado hasta la versión siguiente. Igual si el
    compositor se reinicia dos veces seguidas recién puesto. De esto, y de volver a ponerlo
    después de cualquier otro reinicio, se ocupa `glazier.rs`.
- **Programas que tardan.** El tamaño mínimo de una ventana se le pregunta a su programa
  desde otro hilo, porque mientras carga puede no contestar. Hasta que atiende se le ve
  en su hueco gracias al escenario, segundo y medio como mucho, y la tardanza no se toma
  por un límite de tamaño. En cuanto se usa otra ventana, el escenario se retira.
- **Ratón.** Windows avisa de lo que hace la ventana activa con lo mismo que del puntero que
  pasa por ella, hasta mil veces por segundo. Al primer aviso que no interesa se deja de
  escuchar un cuarto de segundo y después se mira si la ventana se movió.
- **Barra y paneles.** Solo se repinta y se entrega a Windows la zona que cambia. Una
  lista que se desplaza mueve lo que ya estaba pintado y pinta la franja que asoma
  (`core/slide.rs`), y las pruebas miran punto por punto que quede como pintada entera.
  Cuando no se mueve nada no hay ningún temporizador de animación.
- **Dibujo.** Todas las ventanas se pintan con el procesador, con código propio y solo cuando
  cambia el resultado. Un dispositivo de GPU costaría decenas de MB para pintar unas pocas
  veces por minuto. Direct2D sabe pintar sin ella, pero carga uno por programa: 3 MB y cuatro
  hilos más, y al mover algo se llevaba ocho de cada diez partes del gasto.
  - `core/paint.rs` pinta las cajas, los bordes, las curvas y las imágenes sobre la memoria de
    la ventana. No tiene nada de Windows.
  - `letters.rs` le pregunta a DirectWrite, que es quien coloca las letras en Windows, dónde va
    cada una y qué tapa, y lo guarda. Volver a pintar un texto es poner manchas ya hechas.
  - Tiene que verse como lo deja Direct2D, y las pruebas comparan los textos con él punto por
    punto. Se aparta en tres cosas, a propósito: los bordes que caen entre dos puntos se tapan
    con su parte exacta, las líneas se doblan y acaban en redondo, y los emojis salen a color
    pero sin degradados, que piden cargarlo entero.
  - A cambio, los lectores de pantalla no leen lo que se dibuja así. Es algo pendiente.
- **Memoria.** Cada panel carga lo suyo al abrirse y lo suelta entero al cerrarse.
- **Arrancar.** `tessera.exe` se arranca muchas veces, con cada programa que se abre y con el
  centro de control, y `tessera-explorador.exe`, con cada carpeta. Por eso las bibliotecas de Windows se
  cargan la primera vez que se usan y no todas al empezar, que costaba unas doce milésimas de segundo de
  procesador cada vez. La lista está en el `build.rs` de cada uno, y `tests/bibliotecas.rs` falla si se
  queda alguna fuera.
- **Juegos.** Con una ventana a pantalla completa se detienen temporizadores,
  dibujo y animaciones, y se oculta la barra de ese monitor con su vidrio. También con la
  sesión bloqueada o la pantalla apagada. El ahorro de batería quita las animaciones.

Los límites se comprueban en cada cambio: `crates/app/tests/consumo.rs` falla si el
programa pasa de 8 MB o del 0,5 % de un núcleo en reposo, o si los paneles no devuelven
lo que ocuparon.

## Inicio

El índice (`index.rs`) lee la lista de programas de Windows, la carpeta del menú Inicio
de cada uno y los juegos instalados con Steam (`steam.rs`), y `core/catalog.rs` decide
a qué grupo va cada uno: primero una tabla de programas conocidos (`programas.txt`),
después si es un juego por su carpeta, si es una herramienta de Windows por la suya, y al
final por palabras de su nombre. Los más usados salen de lo que Windows ya apunta para su
propio inicio (UserAssist) y de lo que se abre desde Tessera; lo de hace un mes cuenta la
mitad. Lo que se fija, se pliega o se cambia de grupo se guarda en `inicio.json`.

Los **archivos** salen del índice que Windows ya mantiene (`files.rs`): no hay otro servicio ni
otro índice. Solo se buscan nombres. Pregunta un proceso aparte, y si se escribe deprisa solo
contesta a lo último.

- Contesta dos veces. En el acto, con los nombres que tienen palabras que empiezan por las
  escritas. Si queda sitio en la lista y nadie sigue escribiendo, con los que las llevan en
  cualquier otra parte, que van debajo: en `informe-marzo.docx` el índice solo ve la palabra
  «informe», y para encontrar «marzo» Windows tiene que mirar todos los nombres. Con 10.000
  archivos son unas 20 milésimas de procesador.
- Mientras llega una respuesta se enseñan los de la anterior que todavía encajan, y así la
  lista no parpadea. Al llegar no cambia lo que elegiste con las flechas, y con un botón del
  ratón pulsado espera a que lo sueltes.
- Intro abre lo mismo con prisa que sin ella: si los archivos pueden cambiar lo primero, los
  espera dos segundos como mucho.
- Lo que al abrirse ejecuta algo no se elige solo. Lo borrado hace un momento no sale, y
  tampoco lo que guardan los programas en `AppData` y `ProgramData`.

## Centro de control y notificaciones

Qué hay en los dos paneles, cómo se ve y qué hace cada clic y cada tecla está en `core` (`center.rs` y
`notices.rs`, cada uno con su `_view`), sin nada de Windows. Preguntarle a Windows por todo eso carga
decenas de bibliotecas. Lo hace otro proceso, `tessera.exe --centro` (`center/`), que nace al abrir uno
de los dos y termina al cerrarlo. Dentro, cada cosa va en su hilo, porque algunas tardan: un monitor
puede necesitar décimas de segundo para decir su brillo.

- **Sin esperas.** El panel sale en el acto, con lo que se sabía la última vez, y lo que falta llega
  después. Lo que pides se ve hecho antes de que Windows conteste. Si Windows no quiere hacerlo, el panel
  lo dice; si en cinco segundos no contesta, vuelve a verse como estaba.
- **El uso del procesador** no cuenta lo que cuesta abrir el panel (`core/cpu.rs`). Al principio se ve la
  media desde la última vez que cambiaste de ventana, y lo que se lee en el primer medio segundo no se usa.
- **Lo que Windows avisa no se vuelve a preguntar**: el sonido, la red, el Wi-Fi y el Bluetooth. Del modo
  de energía y de la luz nocturna no avisa, y se miran cada dos segundos, solo con el panel abierto.
- **Lo que suena** (`center/media.rs`) avisa, pero también se mira cada dos segundos. Si se reinicia el
  servicio de Windows que lleva la cuenta, a quien le hubiera preguntado antes ya no le dice nada, y tampoco
  le falla. Por eso se le pregunta cada vez desde el principio, que cuesta menos de dos milésimas de segundo.
- **Las notificaciones** (`center/notices.rs`). Lo que cuesta es saber de qué programa es cada una, y por
  eso solo se leen las que no se conocían. Cuando llega una, Windows lo apunta en su registro, y esperar a
  que ese apunte cambie (`arrivals.rs`) no gasta nada. De las que se quitan en otro sitio no avisa: se
  vuelve a pedir la lista tras un descanso mil veces más largo que lo que se tardó en leerla, y de medio
  minuto como mucho.
- **El punto de la hora** (`news.rs`). Con los paneles cerrados solo queda esa espera. Cuando llega una, se
  deja que se vaya su cartel, y entonces ese otro proceso mira una vez si sigue ahí y termina. Con el punto
  puesto solo se vuelve a mirar al pasar a otra ventana, porque muchos programas quitan las suyas cuando se
  leen en ellos. Entre una vez y otra pasa medio minuto como mínimo.
- **Lo que Windows no documenta.** La salida de sonido se cambia como lo hacen todos los programas que la
  cambian, y la luz nocturna, reescribiendo el valor en el que Windows la guarda. Si ese valor no es
  exactamente como se espera no se toca, y el botón abre su página de Configuración.
- **Si ese proceso se cae** se arranca otro, una vez. A la segunda, las notificaciones las enseña Windows,
  y el centro de control sigue con lo que sabe Tessera.
- **Límites comprobados** (`crates/app/tests/consumo_paneles.rs`): cada panel se abre y se cierra cuatro
  veces al lado del de Windows, en la misma máquina y con las mismas notificaciones. Entre Tessera, ese otro
  proceso y los servicios de Windows que trabajan para ellos tienen que gastar menos procesador que los de
  Windows; abiertos, ocupar menos de 6 MB, y al cerrarlos, dejar menos de uno.

## Administrador de tareas

Es un programa aparte para que Tessera no gaste más por tenerlo. Ocupa el lugar del de
Windows cuando lo pides con Ctrl+Mayús+Esc, desde los menús, el inicio o su botón en la
barra (`OWN` en `programs.rs`). El de Windows sigue entero y se abre si el propio falta, se
cierra con un error, no contesta o no enseña nada en cinco segundos. Durante un juego y con
un programa de administrador delante, donde el gancho del teclado no recibe teclas, sale el
de Tessera solo con el reemplazo puesto.

- **Lectura.** Un hilo pide a Windows todos los procesos en una sola llamada, una vez por
  segundo y solo con la ventana a la vista. Minimizado, en otro escritorio o con la sesión
  bloqueada no lee nada. Un proceso se reconoce por su número y por cuándo nació, porque
  Windows reutiliza los números.
- **Cifras.** El procesador, sobre todo el equipo, como el de Windows. El disco suma lo que
  cada proceso lee y escribe, también lo que sale de la memoria, y puede dar más que el de
  Windows. En la tarjeta gráfica cuenta su motor más ocupado. La lista sale enseguida, con
  una raya en lo que aún no se ha medido: lo que se lee en el primer medio segundo no se
  usa, porque contaría lo que cuesta abrir la ventana.
- **Columnas** (`core/columns.rs`). Solo se lee lo que está puesto. La red de cada proceso se le
  pregunta a Windows, que sin permisos de administrador no contesta de sus servicios: ahí sale una
  raya. Cuenta también lo que un programa se manda por dentro del equipo. La tarjeta gráfica sale
  de los contadores de Windows (`engines.rs`), leídos sin la biblioteca de siempre, que costaba
  9 MB y un cuarto de segundo. La línea de comandos no se apunta en ningún sitio. El consumo de
  energía no está, porque Windows no dice cómo lo calcula.
- **Nombres.** Cómo se llama un programa lo dice su archivo, y abrir uno por uno los de todos
  los procesos era la cuarta parte de lo que costaba abrir la ventana. Se recuerdan de una
  vez para otra en `nombres.json`, con el tamaño y la fecha de cada archivo: si algo de eso
  cambia, se vuelve a leer. La ruta se le pregunta a Windows sin abrir el proceso.
- **De quién es cada proceso** (`owners.rs`). Se le pregunta una sola vez. Sin permisos de
  administrador algunos no contestan: entonces lo dice el servicio que corre en él o, en los
  de Windows que usan siempre la misma cuenta, su nombre. Si no se sabe, sale una raya.
- **Historial** (`history.rs`). Es lo que Windows ya anota cada hora, la misma fuente que usa
  su Administrador de tareas, y solo lo de tu cuenta. Son miles de anotaciones, así que las
  suma un proceso corto (`tessera-tareas.exe --historial`) que devuelve una fila por programa
  y se cierra con toda su memoria. No se guarda en ningún sitio ni sale del equipo.
- **Servicios** (`services.rs`). La lista entera se pide en una llamada, y solo se rehace si
  algo ha cambiado. No se para el que otros en marcha necesitan. Se arrancan y se paran con
  los permisos que haya; si no bastan, lo hace una herramienta de Windows (`sc.exe`,
  `net.exe`), que pide confirmación.
- **Inicio** (`startup.rs`). Lo del registro, lo de la carpeta de inicio y las aplicaciones de
  la Tienda. Lo de estas Windows lo guarda en otro sitio, que Microsoft no documenta: se lee ahí
  y, al cambiarlo, queda lo mismo que deja Configuración, comprobado valor por valor. Solo salen
  las que siguen instaladas y conservan esa tarea en su manifiesto: lo de las que ya no puede
  quedarse ahí.
- **Lo que no ofrece.** Terminar lo que tumbaría Windows ni la prioridad de tiempo real, que
  puede dejar el equipo sin responder. Finalizar un árbol de procesos enseña antes cuáles son.
- **Ventana.** `frame.rs` es una ventana corriente con el marco de Windows, el dibujo de los
  paneles y el mismo vidrio. Entra en el mosaico como cualquier otra.
- **Límites comprobados** (`crates/tareas/tests/consumo.rs`): 12 MB con la lista de
  procesos a la vista y 15 con las demás páginas; 3 % de un núcleo, 5 con las gráficas y 0,1 sin
  verse.

## Visor de fotos

Es un programa aparte, con la misma ventana (`frame.rs`) que el Administrador de tareas.

- **La foto la mueve Windows** (`board.rs`). Se entrega una vez a su compositor, encogida al tamaño
  al que se ve. Ampliar, girar, arrastrar y pasar a otra es decirle dónde ponerla en cada cuadro;
  nadie la vuelve a pintar. No hace falta un dispositivo de GPU ni guardarla aquí, y quieta no
  trabaja nadie. Al parar, un punto de la imagen es un punto de la pantalla.
- **Lectura** (`reader.rs`, `decode.rs`). La hacen los códecs de Windows en hilos aparte, y empieza
  antes de que haya ventana. Una foto grande no se lee entera si el códec sabe darla ya encogida. Al
  ampliar se lee solo el trozo que se ve, con su detalle, y la siguiente en el sentido en el que vas
  ya está leída. Si pasas muchas deprisa solo cuenta la última. A los diez segundos sin tocar nada
  se suelta lo que se guardaba para ir más rápido.
- **El archivo no se toca.** Se abre dejando que otros lo borren, lo muevan o lo cambien, y se
  cierra en cuanto se ha leído. Girar solo cambia lo que ves. Borrar es mandar a la Papelera, y si
  no puede ir se pregunta siempre antes: si no cabe, Windows; si ese disco no tiene o está
  apagada, el visor, porque con ella apagada Windows la borraría sin decir nada.
- **Lo que hace Windows** (`act.rs`), como imprimir o mandar a la Papelera, carga decenas de
  bibliotecas. Lo pide el mismo ejecutable con otra orden, que termina con ello.
- **Con cuál se abren tus fotos** (`openers.rs`) lo eliges tú en la Configuración de Windows, que no
  deja que un programa lo cambie. Tessera solo se apunta en esa lista, en tu cuenta y sin permisos
  de administrador, y se borra de ella con `photos = false` o al dejar Windows como estaba. Mientras
  no elijas, cada tipo se abre con lo de siempre, y con el de Tessera los que no abría nadie.
- **Límites comprobados** (`crates/fotos/tests/consumo.rs`): 8 MB y 0,03 % de un núcleo con una foto
  de 24 megapíxeles a la vista, y lo mismo minimizado.

## Mapa del disco

Otro programa aparte con la misma ventana. Solo mira: lo único que puede cambiar es mandar a la
Papelera lo que se le pida.

- **Lectura** (`walk.rs`). Varios hilos recorren las carpetas a la vez, con menos prioridad que lo
  que estés usando; en un disco de los que giran, solo dos. Windows da juntos los nombres y los
  tamaños de cada carpeta, y no se abre ningún archivo ni se baja nada de la nube. La carpeta en la
  que entras se lee antes que las demás.
- **Lo que cuenta** es lo que ocupa cada archivo en el disco, no lo que dice medir. Casi todos los
  de Windows tienen varios nombres y solo se cuentan una vez, igual que cualquiera de más de 1 MB.
  Los enlaces a otras carpetas no se siguen. Lo que Windows no deja ver sale aparte.
- **Memoria** (`core/disk.rs`). Se guardan las carpetas y no los archivos: los de las que se ven se
  vuelven a leer al dibujarlas. Con 1.200.000 archivos son 17 MB.
- **El mapa** (`core/treemap.rs`, `map.rs`) lo pinta otro hilo en una sola imagen, y pasar de una
  carpeta a otra es ampliarla o encogerla en el compositor de Windows, como las fotos. Mientras se
  lee se rehace dos veces por segundo, pero no cuando estás apuntando a algo.
- **Borrar** (`act.rs`). Lo hace otro proceso, que siempre pregunta, y lo elegido es que no. Si no
  puede ir a la Papelera no se borra: se dice por qué y se ofrece abrir su carpeta. Solo queda un
  caso en el que Windows pregunta si borrarlo para siempre: una carpeta con algo dentro de ruta
  demasiado larga para la Papelera.
- **Lo que no se ofrece borrar**: lo de Windows, los programas, las carpetas de cada usuario y lo
  marcado como del sistema. Tampoco nada antes de haberlo leído todo, ni lo que tenga un nombre
  acabado en punto o en espacio: Windows se lo quita, y borraría otra cosa.
- **Límites comprobados** (`crates/disco/tests/consumo.rs`): 18 MB y 0,03 % de un núcleo con la
  carpeta de Windows entera ya leída, y lo mismo minimizado.

## Calculadora

Otro programa aparte con la misma ventana. Las cuentas y lo que se ve están en `core`, sin nada de
Windows, y las que se escriben en el inicio de Tessera las hace el mismo código.

- **Los números** (`number.rs`) son decimales de 38 cifras y se enseñan 16, o 32 en la científica.
  Por eso 0,1 + 0,2 es 0,3, y 1 ÷ 3 × 3, 1. Las funciones (`math.rs`) se calculan con las mismas
  cifras. En «Programador» son enteros de 8 a 64 bits (`bits.rs`).
- **La operación** (`calc.rs`) es una fila de piezas que se calcula entera con cada tecla, y así se
  puede corregir en cualquier sitio. Lo que está a medias también vale algo: si falta cerrar un
  paréntesis, se cierra al final.
- **Las gráficas** (`graph.rs`) usan los números del procesador, que para dibujar sobran
  (`formula.rs`). La función se mira cada dos puntos de la ventana y más donde se dobla, con un
  tope, y donde da un salto no se une. Un punto notable se afina hasta donde llegan los números, no
  hasta donde se ve. Lo que pide el ratón se hace una vez por cuadro, aunque avise más veces.
- **Comparada con otros programas**: las cuentas y las funciones, con `decimal` y `mpmath`, y los
  conversores, con `pint`, todos de Python.
- **Límites comprobados** (`crates/calculadora/tests/consumo.rs`): 6 MB y 0,03 % de un núcleo
  quieta, también con una gráfica a la vista, y lo mismo minimizada.

## Bloc de notas

Otro programa aparte con la misma ventana, y con un editor propio. El que trae Windows para otros
programas, RichEdit, junta todas las maneras de acabar una línea en una, y así un archivo no se puede
guardar como estaba; con uno de 40 MB tardaba casi tres segundos y ocupaba 97.

- **El texto** (`core/text.rs`) va en trozos: los que nadie ha tocado son el archivo tal como se leyó,
  y al escribir solo se copia el que cambia. Una copia entera es la lista de trozos, así que guardar,
  imprimir y apuntar lo no guardado trabajan con una mientras se sigue escribiendo.
- **Lo que se ve** (`core/page.rs`). Solo se colocan los renglones a la vista, y una línea larguísima
  se parte cada 4.096 letras. Escribir cuesta lo mismo en un archivo de una línea que en uno de medio
  millón.
- **Las codificaciones** (`core/codec.rs`). Se reconocen UTF-8, UTF-16 y las de antes de Unicode, y
  leer un archivo y guardarlo sin tocarlo da los mismos bytes, aunque no sea un texto. Con un UTF-16
  estropeado no es posible, y se avisa. Si algo que has escrito no existe en la suya, se pregunta antes
  de guardarlo.
- **Guardar** (`files.rs`). Se escribe otro archivo al lado y se cambian de una vez, con sus permisos y
  su fecha de creación: si se va la luz queda uno de los dos entero. Donde no se puede, se escribe en
  él. Si otro programa lo ha cambiado mientras tanto, se pregunta.
- **Lo que no se guarda** (`nest.rs`) se apunta en `%LOCALAPPDATA%\Tessera\notas` a los dos segundos de
  escribirlo, o algo más si es muy grande, y al cerrar la ventana. Cada una tiene su lista de pestañas,
  y la de la que se cayó la recoge la siguiente. Se apaga en «Ver», y entonces pregunta al cerrar.
- **El corrector** (`spell.rs`) es el de Windows. Vive en un hilo que se va, con sus diccionarios, si en
  medio minuto no se le pregunta nada. Solo mira lo que se ve, cuando se deja de escribir, y lo que ya
  sabe de un párrafo no lo pregunta otra vez. Usa los idiomas de la configuración de Windows, hasta
  tres, y si no está el diccionario de uno, el de otro de su familia: para el español de Chile, el de
  España o el de México.
- **Las ventanas de Windows** (`dialogs.rs`), como las de abrir, guardar e imprimir, cargan decenas de
  bibliotecas que luego se quedan. Las abre otro proceso, que termina con ellas.
- **Con cuál se abren tus textos** lo eliges tú, igual que con las fotos. Tessera se apunta como otro
  programa, y nunca para archivos que hacen algo al abrirse, como los `.bat` o los `.reg`.
  `notepad.exe` no se toca: abre siempre el de Windows.
- **Probado a golpes.** Las pruebas de `core` juegan miles de partidas de teclas, clics, archivos que
  cambian y cierres de repente, y comparan cada una con un modelo sencillo que no puede perder nada.
- **Límites comprobados** (`crates/notas/tests/consumo.rs`): 6 MB y 0,03 % de un núcleo con un texto a
  la vista, y lo mismo minimizada. Con un archivo de 36 MB, 50.

## Explorador de archivos

Otro programa aparte con la misma ventana. Qué se ve y qué hace cada clic y cada tecla está en `core`
(`browse.rs` y los que empiezan igual), sin nada de Windows. La ventana no espera a nadie: ni a un disco
dormido, ni a la red, ni a un icono. Y en ella no entra código de otros programas: va en procesos que acaban
con lo suyo.

- **Leer una carpeta** (`reader.rs`). Lo hace un hilo por carpeta, que la entrega entera y ya ordenada
  como la ordena Windows. De los archivos solo se lee lo que dice la carpeta: no se abre ninguno ni se
  baja nada de la nube. Mientras llega se ve un instante la anterior, y a las cuatro décimas se dice que se
  está abriendo.
- **Lo que cambia** (`watch.rs`) lo cuenta Windows, y quieta no gasta nada. Una carpeta que cambia sin
  parar se relee como mucho el 2 % del tiempo. Tenerla abierta no impide que otro programa le cambie el
  nombre o la borre: se suelta en cuanto alguien lo intenta.
- **Los iconos y las miniaturas** (`portraits.rs`) los hace otro proceso, porque los de algunos archivos
  los dibujan otros programas. Solo se piden los que se ven. Los que valen para muchos se guardan para la
  próxima vez. El de un programa se lee de su propio archivo: sale el que enseña Windows, y preguntárselo
  a él cuesta unas diez veces más.
- **La vista rápida y los datos** (`core/browse_peek.rs`, `core/browse_facts.rs`). Las fotos, las páginas de
  los PDF (`pdf.rs`) y los datos de cada archivo los saca Windows en ese mismo proceso. Si uno lo tumba o lo
  deja colgado, se da por imposible y la ventana arranca otro. Tiene la memoria contada: a un PDF de 2 KB
  hecho con mala idea le caben cien millones de páginas. De un texto se lee como mucho el primer MB. Una
  foto grande no se guarda en ningún sitio.
- **Copiar, mover y borrar** (`quick.rs`, `doer.rs`). Lo que cabe hacer al momento se hace al momento:
  crear, cambiar un nombre y mover dentro de la misma unidad. Lo demás lo hace Windows, con sus preguntas,
  en un proceso que lo termina aunque se cierre la ventana. Borrar es mandar a la Papelera, y lo que no
  puede ir se pregunta antes. `Ctrl`+`Z` deshace lo que de verdad pasó, y lo que sobra al deshacer va
  también a la Papelera: nunca se borra nada. Lo que se copia encima de otro archivo no se puede deshacer.
- **Comprimir y extraer** (`zips.rs`). Con lo que trae Windows, en ese proceso. Un comprimido se abre por su
  clase, y así da igual a qué programa se le haya dado su tipo. Lo que sale lleva siempre un nombre libre: no
  pisa nada, y se deshace como lo demás. Uno hecho con mala idea no puede dejar nada fuera de su carpeta.
- **Arrastrar** (`crates/app/src/drag.rs`). Es el de Windows y vale con cualquier programa. Diga lo que
  diga quien reciba algo, aquí no se borra nada por habérselo llevado. Lo que otro programa trae y aún no
  es un archivo, como la imagen de una página o algo de un zip, se guarda antes en una carpeta aparte
  (`loose.rs`), con un nombre que no pueda hacer daño.
- **Una pestaña que cambia de ventana** (`apart.rs`, `core/browse_apart.rs`). Cada ventana es un programa, así
  que viaja con su sitio y su historia: con el arrastre de Windows a la que ya está abierta, y por su entrada
  a la que sale nueva. Quien la recibe no se cree lo que llega: escribe las rutas como toca y recorta lo que
  sobra. La de antes no la suelta hasta que la otra dice que se la ha quedado.
- **Los menús de Windows** (`shell.rs`), las propiedades y «Compartir» van en otro proceso. Ahí entra el
  código de todos los programas que se han apuntado a ellos.
- **Buscar** (`search.rs`). Primero se filtra lo que ya se ve. A la vez un hilo con poca prioridad mira los
  nombres de las carpetas de dentro, de fuera hacia dentro, y se para al llegar a 10.000. No entra en las
  escondidas, en las que llevan a otro sitio ni en las que solo están en la nube.
- **El inicio** (`recents.rs`, `core/jumps.rs`). Los archivos recientes, los favoritos y las carpetas ancladas
  son los de Windows y se leen de las listas que guarda. Cómo son no está documentado: solo vale la que
  cuadra hasta el último byte, y si no, los accesos directos de siempre.
- **Probado a golpes**, como el bloc de notas: miles de partidas de teclas, clics, archivos que cambian y
  carpetas que desaparecen, comparadas con un modelo sencillo.
- **Límites comprobados** (`crates/explorador/tests/consumo.rs`): con carpetas de 100, 1.000 y 10.000
  archivos, al lado del Explorador de Windows y en ventanas iguales, tiene que tardar y trabajar menos al
  abrirse y al ir de una a otra, y trabajar menos al recorrerlas. Quieto, 0,03 % de un núcleo y 15 MB, y al
  cerrarlo no queda nada.

## En el lugar de las herramientas de Windows

Con «Ocupar el lugar de las herramientas de Windows» en el menú de Tessera, su Administrador
de tareas y su calculadora salen también desde Windows+R u otro programa; el primero, además, desde
el menú Inicio de Windows. Es un cambio para todo el equipo y lo confirma un administrador
(`replace.rs`).

- **Cómo.** El valor `Debugger` en `HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image
  File Execution Options\taskmgr.exe`, lo mismo que hace «Replace Task Manager» en Process
  Explorer. No apunta a un programa de Tessera, sino al puente (`bridge.rs`): una copia de
  `tessera.exe` en Archivos de programa.
- **La calculadora.** Hay otros programas que se llaman `calc.exe`, y ese valor los desviaría a
  todos. Su clave lleva `UseFilter` y una parte por archivo, con su ruta entera
  (`FilterFullPath`): los dos de Windows y ninguno más. El menú Inicio de Windows no abre
  `calc.exe` sino la aplicación de la Tienda, que no pasa por aquí: desde ahí sigue saliendo.
- **El puente** pregunta a la Tessera abierta, que contesta desde un hilo aparte aunque el
  resto esté ocupado. Si no dice que sí en 0,8 segundos, el puente abre el de Windows. No lo
  impiden Tessera cerrada, parada o borrada, otra cuenta ni el modo seguro.
- **Ctrl+Alt+Supr** abre siempre el de Windows: es la salida de emergencia, y lo que sale ahí
  tiene permisos que el de Tessera nunca tiene. Lo mismo «Ejecutar como administrador» y F12.
- **Al ponerlo** se comprueba que se abren los dos. Si algo falla se deshace, y si ya lo
  reemplazaba otro programa no se toca. Si un antivirus lo quita, no se vuelve a poner solo.
- **El único caso malo** es que alguien borre `puente-3.exe` y deje el valor: el de Windows no
  se abre. Tessera lo nota al abrirla y ofrece dejarlo como estaba.

Las **carpetas** también pasan por el puente, pero no de esa manera: `explorer.exe` es además el escritorio y
la barra de Windows, y en su lugar no se pone nada. Lo que cambia es con qué se abren (`folders.rs`).

- **Cómo.** Los verbos `open` y `explore` de `Directory` y de `Drive`, en `HKCU\Software\Classes`. Así llegan
  los dobles clics del escritorio, los accesos directos y lo que abra cualquier programa. La clave `Folder`,
  que vale para todas, no se toca: por ella pasan cosas que no están en ningún disco, y los antivirus la
  vigilan porque hay virus que la cambian. La Papelera, «Este equipo», los comprimidos y los móviles siguen
  en el de Windows.
- **Solo mientras Tessera está en marcha.** Se pone después de probar que el puente se abre, y se quita al
  cerrarla, en el repaso si se cierra a la fuerza y en cuanto falte el puente. Si otro programa ya abre las
  carpetas, no se le quitan. Como administrador se abren siempre con el de Windows.
- **Dentro de una ventana del Explorador de Windows** un doble clic sigue entrando en esa misma ventana: el
  puente se lo pide (`reveal.rs`). Con `Ctrl`, o con varias elegidas, se abren en la de Tessera.
- **«Mostrar en la carpeta»**, en un navegador o en cualquier otro programa. Quien lo pide abre la carpeta y
  espera, veinte segundos como mucho, a que una ventana diga que la está enseñando para decirle qué
  elegir. El puente dice que es él, con una que no se ve, y se lo cuenta a Tessera. Windows llama a la misma
  carpeta de dos maneras según quién la pida, y hay que contestar por las dos.

## Iconos de notificación

Los programas entregan sus iconos a la ventana de la barra de Windows. Con `icons = true`
Tessera pone delante una ventana suya con el mismo nombre (`notify.rs`), guarda una copia
de cada icono y pasa todos los avisos al Explorador. Así la barra de Windows sigue al día
y no se pierde ninguno al cerrar Tessera, aunque sea de golpe. Los clics se mandan al
programa dueño de cada icono igual que los manda Windows.

Cuando el Explorador se reinicia no admite iconos hasta que avisa a todas las ventanas de que
su barra está lista. Ese aviso no les llega a las que solo reciben mensajes, y se lo repite
Tessera (`Roll`, en `crates/core/src/notify.rs`).

## Seguridad

- **Sin inyección.** Los eventos de ventanas se reciben fuera de proceso.
- **Teclado.** Los atajos usan `RegisterHotKey`, que solo entrega las combinaciones
  configuradas. La tecla Windows y Alt+Tab no se pueden registrar así y necesitan un
  gancho (`input.rs`), igual que Windows+E, Ctrl+Mayús+Esc y la tecla de la calculadora: reconoce esas
  teclas, deja pasar las demás sin guardarlas ni registrarlas y se quita en los juegos. No se instala con las
  cuatro opciones de `[keyboard]` y `task_manager`, `calculator` y `explorer` de `[tools]` en `false`, si no
  hay atajos tuyos en teclas que Windows se reserva.
- **Sin privilegios.** Tessera no se ejecuta como administrador ni instala servicios o
  controladores. Lo que pide esos permisos es opcional y Windows lo confirma cada vez: el
  ayudante y el puente. El ayudante opcional (`helper.rs`) sí es de administrador, pero solo
  acepta dos mensajes numéricos: colocar una ventana y mostrarla u ocultarla. Vive en
  Archivos de programa, que un programa normal no puede modificar, no escribe nada en las
  carpetas del usuario y se quita desde el mismo menú. Tessera tampoco puede cambiarlo:
  cuando una versión trae uno distinto, lo ofrece una vez y Windows vuelve a pedir
  confirmación. El puente está en la misma carpeta. Abierto como administrador solo abre el
  programa de Windows: no pregunta a Tessera ni lee nada que otro programa pueda cambiar.
- **DLL solo del sistema.** El ejecutable no busca bibliotecas en su propia carpeta,
  así que un archivo dejado en Descargas no puede colarse. Para las que se cargan más tarde lo
  dice la primera línea del programa, y `tests/bibliotecas.rs` lo prueba en una carpeta llena de
  archivos que se llaman como ellas.
- **Sin red.** No se conecta a internet ni envía datos: buscar en la web abre tu
  navegador. El registro local no guarda títulos de ventanas. Cuántas veces abres cada
  programa se anota solo en tu equipo, en `usos.json`, para ordenar el inicio; lo que
  apunta Windows se lee al abrirlo y no se guarda. También se queda en tu equipo
  `nombres.json`: qué programas ha visto en marcha el Administrador de tareas y cómo se llaman.
- **Lo que buscas.** Se pregunta al índice de Windows, en el mismo equipo. Va al proceso que
  busca por su entrada y no por la línea de órdenes, que cualquier programa puede leer, y no se
  escribe en ningún sitio. Si algo no se puede abrir, el registro dice qué clase de archivo era
  y no su nombre. Tessera no enciende la búsqueda de Windows ni cambia qué carpetas mira.
- **Archivos de otros.** De Steam solo se leen los suyos, con un tamaño máximo y solo en
  discos del equipo; de las direcciones que haya en el menú Inicio solo se admiten las de
  sus juegos.
- **Las fotos.** Una foto puede venir de cualquiera. Las leen los códecs de Windows, que se
  actualizan con él, con un tamaño máximo, y en el programa que las lee no entran bibliotecas de
  otros ni las que no estén en el equipo. En el registro no quedan sus nombres ni sus carpetas.
- **Lo que hay en tus discos.** El mapa lee nombres y tamaños, y lo que ve se queda en su memoria
  hasta que lo cierras. No lo guarda ni apunta en el registro ningún nombre ni ninguna carpeta.
- **Lo que calculas.** Las operaciones, el historial, la memoria y las funciones de la gráfica se van
  al cerrar la ventana y no se escriben en ningún archivo. De una vez a otra solo se recuerdan la
  página, las medidas elegidas y ajustes como los grados.
- **Lo que escribes.** Lo que no guardas en un archivo se apunta en la carpeta de Tessera de tu cuenta,
  para que siga ahí la próxima vez, y se borra al guardarlo o al cerrar su pestaña. También se
  recuerdan los diez últimos archivos abiertos; las dos cosas se pueden apagar. En el registro no queda
  nada de un texto, ni su nombre ni su carpeta, y al proceso que pregunta o imprime le llega por su
  entrada, que no ve nadie más. El corrector trabaja en el equipo. «Añadir al diccionario» apunta la
  palabra en el de Windows, que vale para todos los programas.
- **Tus archivos y tus carpetas.** El explorador no manda nada fuera del equipo, y en el registro no queda
  ningún nombre ni ninguna ruta, tampoco cuando algo falla. Mirar una carpeta no hace nada con lo que hay en
  ella: no baja archivos de la nube, no hace caso a lo que diga un `desktop.ini` de fuera de Windows ni sale
  a la red a por un icono. Un programa que se hace pasar por otra cosa, como `foto.jpg.exe`, enseña siempre
  el nombre entero. En tu equipo se guardan cómo quieres ver cada carpeta (`explorador-ajustes.json`) y los
  iconos de cada tipo de archivo. Al proceso que copia o borra, y a la ventana que sale con una pestaña de
  otra, les llegan las rutas por su entrada y no por la línea de órdenes, que puede leer cualquier programa.
- **Lo que dicen las notificaciones y lo que suena.** No se escribe en ningún archivo ni en el registro, y
  `tesserac` no lo cuenta. Las que quedaban al cerrar el panel se recuerdan en la memoria de Tessera, para
  enseñarlas al abrirlo otra vez. Tessera no se da permiso para leerlas: se da y se quita en la
  Configuración de Windows, en «Privacidad y seguridad».
- **Registro de Windows.** Solo escribe en una lista cerrada de valores del usuario
  actual y guarda antes el original. La luz nocturna se cambia solo cuando la pulsas. El visor de
  fotos y el bloc de notas se apuntan aparte, en valores que son solo suyos (`openers.rs`), y con qué se abren
  las carpetas se cambia solo si no lo había cambiado nadie (`folders.rs`). La excepción
  es el reemplazo de las herramientas de Windows, que es del equipo entero: lo justo para desviar cada
  una, y solo si no había nada de otro programa.
- **Programas externos.** Solo se lanzan los de tu configuración, sin intérprete de
  comandos. Cualquiera que pueda editar ese archivo puede hacer que Tessera abra
  un programa, igual que con el inicio automático de Windows.
- **Canal de control.** Solo acepta al mismo usuario en el mismo equipo y rechaza
  `exec`, `open`, `power` y `app`.
- **Recuperación.** Antes de ocultar una ventana o cambiar un ajuste se anota en
  `%LOCALAPPDATA%\Tessera\estado.json`. Se deshace al salir, con `tesserac restore` o,
  tras un cierre forzado, gracias al repaso.
- **Finalizar tarea.** Solo a petición, desde el menú de un programa o el Administrador de
  tareas, y con los permisos del usuario. Para uno de administrador, Windows pide confirmación
  cada vez. Los procesos sin los que Windows no funciona no se ofrecen. Antes de terminar uno se
  comprueba que sigue siendo el que elegiste.
- **Programas de inicio.** El Administrador de tareas usa el mismo interruptor que
  Configuración, y solo para los del usuario actual. Lo que decide una directiva se enseña y no
  se toca. Es un cambio tuyo en Windows: no se deshace al salir de Tessera.

## Decisiones

| Decisión | Motivo |
| --- | --- |
| Rust con Win32 directo | Sin runtime ni recolector de basura; el ejecutable es pequeño |
| Interfaz dibujada por CPU | Pintarla con la GPU pide un dispositivo propio y decenas de MB; aquí se pinta pocas veces. El compositor de Windows solo se usa para el vidrio, que no lo necesita |
| Biblioteca de dibujo propia | Direct2D por CPU gastaba varias veces más por cuadro y 3 MB en cada programa. Lo que hace falta son seis formas y poner letras |
| Vigilar con el Programador de tareas | Ya está en marcha en todos los equipos. Un guardián propio era un proceso más a la vista para no hacer nada |
| Leer las carpetas sin el Explorador de Windows | Preguntarle a él mete en la ventana el código de otros programas. Lo que solo sabe hacer él va en procesos aparte |
| No inyectar código | Estabilidad con cada actualización de Windows y compatibilidad con los sistemas antitrampas. A cambio, no se puede modificar el Explorador por dentro |
| Ocultar ventanas de otros escritorios | Desaparecen de la barra de tareas y no consumen dibujo. Exige la recuperación descrita arriba |
| Comodines en vez de expresiones regulares | Un título malicioso no puede bloquear el programa |
