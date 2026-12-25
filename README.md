# Tessera

Un escritorio completo para Windows 11 en un solo programa nativo: mosaico de
ventanas, escritorios, barra con tus programas, inicio, ajustes rápidos, Alt+Tab,
widgets y apariencia. Todo se define en un archivo de texto que se aplica al guardar.

| Antes | En Tessera |
| --- | --- |
| GlazeWM, komorebi | Mosaico automático, nueve escritorios, reglas, atajos y animaciones |
| Rainmeter | Barra y widgets declarativos con datos del sistema o de tus programas |
| Windhawk | Bordes, esquinas, transparencia, barra de tareas propia y ajustes de Windows |

## Qué no hace

Tessera no inyecta código en otros procesos. Por eso no puede cambiar por dentro
el Explorador, el menú Inicio o el menú contextual, como sí hacen algunos mods de
Windhawk. En su lugar pone los suyos: oculta la barra de Windows mientras está
abierto y la devuelve al salir.

Windows no deja que un programa normal mueva ventanas de administrador, como el
Administrador de tareas. Para incluirlas, activa «Colocar también los programas de
administrador» en el menú del icono de Tessera; Windows pedirá confirmación una vez.

## Uso

Tessera sustituye a la barra de tareas:

- **Izquierda:** inicio y escritorios. La rueda del ratón sobre los números cambia de
  escritorio.
- **Centro:** programas anclados y abiertos. Clic para abrir, traer al frente o
  minimizar; botón central para otra ventana; botón derecho para anclar o cerrar.
- **Derecha:** la flecha abre los iconos de notificación, con sus clics y sus menús de
  siempre. El reloj abre volumen, música, modo oscuro y calendario.

El inicio tiene arriba lo que fijas y lo que más usas, y debajo todos los programas por
grupos: juegos (también los de Steam), internet, oficina, programación… Las
herramientas de Windows van aparte, plegadas al final. Un clic en un título pliega o
despliega su grupo. Con el botón derecho sobre un programa lo fijas, lo anclas a la
barra o lo llevas a otro grupo.

También basta con escribir: encuentra programas, páginas de Configuración, hace cuentas
y, si no hay nada, busca en la web.

1. Descarga el zip de [Releases](https://github.com/Bacchi701/tessera/releases), extráelo
   en una carpeta fija y abre `tessera.exe`. Aparece un icono junto al reloj. El
   ejecutable no está firmado, así que Windows puede pedir confirmación la primera vez.
2. Clic en el icono y «Editar configuración». Los cambios se aplican al guardar.
3. Para que arranque con Windows, marca «Iniciar con Windows» en ese menú.
4. Para actualizar, abre la versión nueva: cierra la que estaba y ocupa su lugar,
   también al arrancar con Windows.

| Atajo | Acción |
| --- | --- |
| `Windows` | Inicio |
| `Alt` + `Tab` | Cambiar de ventana, con vistas en vivo |
| `Alt` + `Mayús` + `C` | Ajustes rápidos |
| `Alt` + `H` `J` `K` `L` | Mover el foco |
| `Alt` + `Mayús` + `H` `J` `K` `L` | Mover la ventana |
| `Alt` + `1`…`9` | Ir a un escritorio |
| `Alt` + `Mayús` + `1`…`9` | Enviar la ventana a un escritorio |
| `Alt` + `N` | Cambiar la disposición |
| `Alt` + `M` | Ventana a pantalla completa dentro del escritorio |
| `Alt` + `Mayús` + `Espacio` | Alternar flotante |
| `Alt` + `Mayús` + `P` | Pausar el mosaico |

También se puede arrastrar una ventana sobre otra para intercambiarlas y cambiar
el tamaño con el ratón; las demás se van acomodando mientras tanto.

## Dejar todo como estaba

`tesserac restore` cierra Tessera, muestra las ventanas ocultas, devuelve la barra
de tareas y los ajustes de Windows a sus valores originales y quita el inicio
automático. Si Tessera se cierra de forma inesperada, un pequeño proceso guardián
devuelve las ventanas y la barra por sí solo. Es el otro «Tessera» que aparece en el
Administrador de tareas y ocupa menos de 1 MB.

## Documentación

- [Configuración](docs/configuracion.md)
- [Arquitectura, rendimiento y seguridad](docs/arquitectura.md)

## Créditos

- Las transiciones de ventanas siguen la técnica de
  [smooth](https://github.com/fursonek/smooth), en concreto de sus componentes con
  licencia MIT/Apache-2.0.
- Recibir los iconos de notificación y separar las herramientas de Windows se aprendió de
  [WinRust](https://github.com/HuhDept/WinRust) (MIT, © 2026 Lemxy).

## Compilar

```
cargo build --release
```

La lógica (`crates/core`) se prueba en cualquier sistema con
`cargo test -p tessera-core`. Las pruebas de `crates/app` abren ventanas reales y
necesitan una sesión de Windows.
