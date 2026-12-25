# Tessera

Personalización de Windows 11 en un solo programa nativo: mosaico de ventanas,
escritorios, barra, widgets y apariencia. Todo se define en un archivo de texto
que se aplica al guardar.

| Antes | En Tessera |
| --- | --- |
| GlazeWM, komorebi | Mosaico automático, nueve escritorios, reglas, atajos y animaciones |
| Rainmeter | Barra y widgets declarativos con datos del sistema o de tus programas |
| Windhawk | Bordes, esquinas, transparencia, barra de tareas propia y ajustes de Windows |

## Qué no hace

Tessera no inyecta código en otros procesos. Por eso no puede cambiar por dentro
el Explorador, el menú Inicio o el menú contextual, como sí hacen algunos mods de
Windhawk. Tampoco mueve ventanas de programas abiertos como administrador, porque
Windows lo impide.

## Uso

1. Descarga el zip de [Releases](https://github.com/Bacchi701/tessera/releases), extráelo
   en una carpeta fija y abre `tessera.exe`. Aparece un icono junto al reloj. El
   ejecutable no está firmado, así que Windows puede pedir confirmación la primera vez.
2. Clic en el icono y «Editar configuración». Los cambios se aplican al guardar.
3. Para que arranque con Windows, marca «Iniciar con Windows» en ese menú.

| Atajo | Acción |
| --- | --- |
| `Alt` + `H` `J` `K` `L` | Mover el foco |
| `Alt` + `Mayús` + `H` `J` `K` `L` | Mover la ventana |
| `Alt` + `1`…`9` | Ir a un escritorio |
| `Alt` + `Mayús` + `1`…`9` | Enviar la ventana a un escritorio |
| `Alt` + `N` | Cambiar la disposición |
| `Alt` + `M` | Ventana a pantalla completa dentro del escritorio |
| `Alt` + `Mayús` + `Espacio` | Alternar flotante |
| `Alt` + `Mayús` + `P` | Pausar el mosaico |

También se puede arrastrar una ventana sobre otra para intercambiarlas y cambiar
el tamaño con el ratón.

## Dejar todo como estaba

`tesserac restore` cierra Tessera, muestra las ventanas ocultas, devuelve la barra
de tareas y los ajustes de Windows a sus valores originales y quita el inicio
automático. Funciona aunque Tessera se haya cerrado de forma inesperada.

## Documentación

- [Configuración](docs/configuracion.md)
- [Arquitectura, rendimiento y seguridad](docs/arquitectura.md)

## Compilar

```
cargo build --release
```

La lógica (`crates/core`) se prueba en cualquier sistema con
`cargo test -p tessera-core`. Las pruebas de `crates/app` abren ventanas reales y
necesitan una sesión de Windows.
