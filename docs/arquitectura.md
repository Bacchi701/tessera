# Arquitectura

```
crates/core   Lógica pura: disposición, escritorios, configuración, widgets.
              Sin Windows y sin código unsafe. Se prueba en cualquier sistema.
crates/app    Capa de Windows. Produce tessera.exe y tesserac.exe.
```

`core` decide y `app` ejecuta. Los eventos de Windows solo se encolan; el hilo
principal los procesa de uno en uno, actualiza el modelo y aplica la diferencia.

| Hilo | Cuándo despierta |
| --- | --- |
| Principal | Eventos de ventanas, atajos, cambios en la configuración y temporizadores |
| Animador | Solo mientras algo se mueve |
| Teclas | Con cada pulsación, si `[keyboard]` lo pide; nunca durante un juego |
| Iconos de notificación | Cuando un programa cambia el suyo |
| Canal de control | Cuando `tesserac` se conecta |

Lo que gasta mucha memoria o necesita sobrevivir a Tessera va en procesos aparte, que
son el mismo ejecutable con otra orden:

| Proceso | Vida |
| --- | --- |
| Índice de programas e iconos | Un par de segundos cuando cambian los programas instalados |
| Qué suena | Un instante al abrir los ajustes rápidos |
| Abrir un programa | Hasta que enseña su ventana, tres segundos como mucho. Windows carga para ello decenas de bibliotecas, que así no se quedan en Tessera ni detienen su dibujo |
| Guardián | Toda la sesión, dormido: menos de 1 MB en uso. No es hijo de Tessera, para que terminar su árbol de procesos no se lo lleve |
| Ayudante de administrador | Opcional, solo mientras haya ventanas de administrador |

## Rendimiento

- **Reposo.** No hay sondeo. Los temporizadores existen solo si un widget visible
  muestra algo que cambia, y Windows puede agruparlos con otros.
- **Animaciones.** Las ventanas reales se colocan una sola vez, tapadas por un
  «escenario»: una ventana de DirectComposition con miniaturas vivas de cada una, que
  el compositor de Windows mueve por su cuenta a la frecuencia del monitor. Mover o
  redimensionar las ventanas de verdad en cada cuadro obligaría a cada programa a
  redibujarse. Si el sistema no lo permite, se anima solo la posición.
- **Programas que tardan.** El tamaño mínimo de una ventana se le pregunta a su programa
  desde otro hilo, porque mientras carga puede no contestar. Hasta que atiende se le ve
  en su hueco gracias al escenario, segundo y medio como mucho, y la tardanza no se toma
  por un límite de tamaño. En cuanto se usa otra ventana, el escenario se retira.
- **Barra y paneles.** Solo se repinta y se entrega a Windows la zona que cambia. Una
  lista que se desplaza mueve lo que ya estaba pintado y pinta la franja que asoma.
  Cuando no se mueve nada no hay ningún temporizador de animación.
- **Memoria.** La barra y los widgets se dibujan por CPU y solo cuando cambia el
  resultado. Crear un dispositivo de GPU costaría decenas de MB para pintar unas
  pocas veces por minuto. Cada panel carga lo suyo al abrirse y lo suelta entero al
  cerrarse.
- **Juegos.** Con una ventana a pantalla completa se detienen temporizadores,
  dibujo y animaciones, y se oculta la barra de ese monitor. También con la sesión
  bloqueada o la pantalla apagada. El ahorro de batería quita las animaciones.

Los límites se comprueban en cada cambio: `crates/app/tests/consumo.rs` falla si el
programa pasa de 16 MB o del 0,5 % de un núcleo en reposo, o si los paneles no devuelven
lo que ocuparon.

## Inicio

El índice (`index.rs`) lee la lista de programas de Windows, la carpeta del menú Inicio
de cada uno y los juegos instalados con Steam (`steam.rs`), y `core/catalog.rs` decide
a qué grupo va cada uno: primero una tabla de programas conocidos (`programas.txt`),
después si es un juego por su carpeta, si es una herramienta de Windows por la suya, y al
final por palabras de su nombre. Los más usados salen de lo que Windows ya apunta para su
propio inicio (UserAssist) y de lo que se abre desde Tessera; lo de hace un mes cuenta la
mitad. Lo que se fija, se pliega o se cambia de grupo se guarda en `inicio.json`.

## Iconos de notificación

Los programas entregan sus iconos a la ventana de la barra de Windows. Con `icons = true`
Tessera pone delante una ventana suya con el mismo nombre (`notify.rs`), guarda una copia
de cada icono y pasa todos los avisos al Explorador. Así la barra de Windows sigue al día
y no se pierde ninguno al cerrar Tessera, aunque sea de golpe. Los clics se mandan al
programa dueño de cada icono igual que los manda Windows.

## Seguridad

- **Sin inyección.** Los eventos de ventanas se reciben fuera de proceso.
- **Teclado.** Los atajos usan `RegisterHotKey`, que solo entrega las combinaciones
  configuradas. La tecla Windows y Alt+Tab no se pueden registrar así y necesitan un
  gancho (`input.rs`): reconoce esas teclas, deja pasar las demás sin guardarlas ni
  registrarlas y se quita en los juegos. Con `win = false` y `alt_tab = false` en
  `[keyboard]` no se instala.
- **Sin privilegios.** Tessera no se ejecuta como administrador ni instala servicios o
  controladores. El ayudante opcional (`helper.rs`) sí es de administrador, pero solo
  acepta dos mensajes numéricos: colocar una ventana y mostrarla u ocultarla. Vive en
  Archivos de programa, que un programa normal no puede modificar, y se quita desde el
  mismo menú.
- **DLL solo del sistema.** El ejecutable no busca bibliotecas en su propia carpeta,
  así que un archivo dejado en Descargas no puede colarse.
- **Sin red.** No se conecta a internet ni envía datos: buscar en la web abre tu
  navegador. El registro local no guarda títulos de ventanas. Cuántas veces abres cada
  programa se anota solo en tu equipo, en `usos.json`, para ordenar el inicio; lo que
  apunta Windows se lee al abrirlo y no se guarda.
- **Archivos de otros.** De Steam solo se leen los suyos, con un tamaño máximo y solo en
  discos del equipo; de las direcciones que haya en el menú Inicio solo se admiten las de
  sus juegos.
- **Registro de Windows.** Solo escribe en una lista cerrada de valores del usuario
  actual y guarda antes el original.
- **Programas externos.** Solo se lanzan los de tu configuración, sin intérprete de
  comandos. Cualquiera que pueda editar ese archivo puede hacer que Tessera abra
  un programa, igual que con el inicio automático de Windows.
- **Canal de control.** Solo acepta al mismo usuario en el mismo equipo y rechaza
  `exec`, `open`, `power` y `app`.
- **Recuperación.** Antes de ocultar una ventana o cambiar un ajuste se anota en
  `%LOCALAPPDATA%\Tessera\estado.json`. Se deshace al salir, con `tesserac restore` o,
  tras un cierre forzado, gracias al proceso guardián.

## Decisiones

| Decisión | Motivo |
| --- | --- |
| Rust con Win32 directo | Sin runtime ni recolector de basura; el ejecutable es pequeño |
| Interfaz dibujada por CPU | Windows.UI.Composition pide un dispositivo de GPU y decenas de MB; aquí se pinta pocas veces |
| No inyectar código | Estabilidad con cada actualización de Windows y compatibilidad con los sistemas antitrampas. A cambio, no se puede modificar el Explorador por dentro |
| Ocultar ventanas de otros escritorios | Desaparecen de la barra de tareas y no consumen dibujo. Exige la recuperación descrita arriba |
| Comodines en vez de expresiones regulares | Un título malicioso no puede bloquear el programa |
