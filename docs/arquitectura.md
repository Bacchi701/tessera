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
| Canal de control | Cuando `tesserac` se conecta |

## Rendimiento

- **Reposo.** No hay sondeo. Los temporizadores existen solo si un widget visible
  muestra algo que cambia, y Windows puede agruparlos con otros.
- **Animaciones.** Siguen el reloj del compositor, es decir, la frecuencia real del
  monitor. Solo se anima la posición: el tamaño final se aplica una vez, porque
  redimensionar en cada cuadro obliga a cada programa a redibujarse.
- **Memoria.** La barra y los widgets se dibujan por CPU y solo cuando cambia el
  resultado. Crear un dispositivo de GPU costaría decenas de MB para pintar unas
  pocas veces por minuto.
- **Juegos.** Con una ventana a pantalla completa se detienen temporizadores,
  dibujo y animaciones, y se oculta la barra de ese monitor. También con la sesión
  bloqueada o la pantalla apagada. El ahorro de batería quita las animaciones.

Los límites se comprueban en cada cambio: `crates/app/tests/consumo.rs` falla si el
programa pasa de 80 MB o del 0,5 % de un núcleo en reposo.

## Seguridad

- **Sin inyección ni ganchos de teclado.** Los atajos usan `RegisterHotKey`, así que
  Tessera solo recibe las combinaciones configuradas. Los eventos de ventanas se
  reciben fuera de proceso.
- **Sin privilegios.** No pide permisos de administrador ni instala servicios o
  controladores.
- **DLL solo del sistema.** El ejecutable no carga bibliotecas de su propia carpeta,
  así que un archivo dejado en Descargas no puede colarse.
- **Sin red.** No se conecta a internet ni envía datos. El registro local no guarda
  títulos de ventanas.
- **Registro de Windows.** Solo escribe en una lista cerrada de valores del usuario
  actual y guarda antes el original.
- **Programas externos.** Solo se lanzan los de tu configuración, sin intérprete de
  comandos. Cualquiera que pueda editar ese archivo puede hacer que Tessera abra
  un programa, igual que con el inicio automático de Windows.
- **Canal de control.** Solo acepta al mismo usuario en el mismo equipo y rechaza
  `exec` y `open`.
- **Recuperación.** Antes de ocultar una ventana o cambiar un ajuste se anota en
  `%LOCALAPPDATA%\Tessera\estado.json`. Se deshace al salir, al arrancar tras un
  cierre forzado o con `tesserac restore`.

## Decisiones

| Decisión | Motivo |
| --- | --- |
| Rust con Win32 directo | Sin runtime ni recolector de basura; el ejecutable es pequeño |
| No inyectar código | Estabilidad con cada actualización de Windows y compatibilidad con los sistemas antitrampas. A cambio, no se puede modificar el Explorador por dentro |
| Ocultar ventanas de otros escritorios | Desaparecen de la barra de tareas y no consumen dibujo. Exige la recuperación descrita arriba |
| Comodines en vez de expresiones regulares | Un título malicioso no puede bloquear el programa |
