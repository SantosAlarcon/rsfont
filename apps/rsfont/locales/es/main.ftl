# Cadenas en español para RsFont.

app-title = RsFont
app-tagline = Gestor de fuentes

action-scan = Analizar fuentes
action-scanning = Analizando…

language-label = Idioma
theme-label = Tema
theme-system = Sistema
theme-light = Claro
theme-dark = Oscuro

search-placeholder = Buscar fuentes…
filter-format = Formato
filter-format-all = Todos los formatos
filter-variable = Solo fuentes variables
results-count = { $count ->
    [one] { $count } cara de fuente
   *[other] { $count } caras de fuente
  }

column-family = Familia
column-style = Estilo
column-weight = Peso
column-format = Formato
column-variable = Variable
column-installed = Instalada

value-yes = Sí
value-no = No

table-empty = Ninguna fuente coincide con los filtros actuales. Pulsa «Analizar fuentes» para indexar tus carpetas.

detail-title = Detalles de la fuente
detail-empty = Selecciona una fuente de la lista para ver sus detalles.
detail-full-name = Nombre completo
detail-postscript = Nombre PostScript
detail-style = Estilo
detail-weight = Peso
detail-width = Ancho
detail-format = Formato
detail-variable = Variable
detail-axes = Ejes
detail-named-instances = Instancias con nombre
detail-file = Archivo
detail-face-index = Índice de cara
detail-source = Origen
detail-hash = Hash del contenido
detail-diagnostics = Problemas encontrados:
detail-unknown = —

preview-title = Vista previa
preview-presets = Muestra
preview-preset-sentence = Frase
preview-preset-alphabet = Alfabeto
preview-preset-numbers = Números
preview-sample-placeholder = Escribe un texto para previsualizar…
preview-sample-default = El veloz murciélago hindú comía feliz cardillo y kiwi
preview-sample-alphabet = ABCDEFGHIJKLMNOPQRSTUVWXYZ\nabcdefghijklmnopqrstuvwxyz
preview-sample-numbers = 0123456789 !?&,.;:()[]@#$%^&*+-=/
preview-size = Tamaño
preview-size-suffix = px
preview-reset-axes = Restablecer ejes
preview-empty = Escribe un texto para ver la vista previa
preview-rendering = Renderizando la vista previa…
preview-alt = Vista previa de la fuente
preview-axes = Ejes
preview-instance = Instancia
preview-instance-custom = Personalizado
axis-wght = Peso
axis-wdth = Ancho
axis-opsz = Tamaño óptico
axis-slnt = Inclinación
axis-ital = Cursiva
preview-error-io = Error en la operación de archivos: { $message }
preview-error-decode = No se pudo decodificar el archivo de la fuente.
preview-error-missing-face = No se encontró la cara seleccionada en el archivo.
preview-error-source-changed = El archivo de fuente cambió en el disco después de analizarlo. Vuelve a analizar.
preview-error-too-large = El texto de la vista previa es demasiado grande para renderizar.

source-user = Fuentes del usuario
source-system = Fuentes del sistema
source-custom = Carpeta personalizada

dirs-title = Carpetas
dirs-add = Añadir
dirs-add-hint = Ruta de una carpeta
dirs-remove = Quitar

install-section = Instalar
install-target-user = Usuario (sin permisos de administrador)
install-target-system = Sistema (requiere permisos de administrador)
install-button = Instalar
installing = Instalando…
uninstall-button = Desinstalar
uninstalling = Desinstalando…

style-normal = Normal
style-italic = Cursiva
style-oblique = Oblicua

installed-title = Fuentes instaladas
installed-empty = Todavía no hay nada instalado.

status-initial = Listo. Pulsa «Analizar fuentes» para indexar tus carpetas.
status-scanning = Analizando fuentes…
status-scan-complete = Análisis terminado: { $indexed } caras nuevas en { $files } archivos, { $removed } eliminadas, { $unchanged } sin cambios, { $problems } problemas.
status-installed = Se ha instalado { $family } en la carpeta { $target }.
status-uninstalled = Se ha desinstalado { $family }.
status-dir-removed = Carpeta quitada de la lista de análisis.
status-stats = { $files } { $files ->
    [one] archivo
   *[other] archivos
} · { $faces } { $faces ->
    [one] cara
   *[other] caras
} · { $installs } instaladas

target-user = Usuario
target-system = Sistema

error-scan = Error al analizar: { $message }
error-query = No se pudieron cargar las fuentes: { $message }
error-install-elevation = Se necesitan permisos de administrador para instalar en la carpeta de fuentes del sistema. Ejecuta RsFont con permisos elevados e inténtalo de nuevo.
error-install-already = Esta fuente ya está instalada para ese destino.
error-install-destination = Ya existe un archivo con el mismo nombre en la carpeta de destino.
error-install-source-changed = El archivo de fuente de origen cambió después de analizarlo. Vuelve a analizar.
error-install-source-missing = El archivo de fuente de origen ya no existe.
error-install-hash-mismatch = El archivo instalado ha cambiado en el disco, así que no se ha eliminado.
error-install-cache = No se pudo actualizar la caché de fuentes del sistema: { $message }
error-install-io = Error en la operación de archivos: { $message }
error-worker-unavailable = El proceso en segundo plano se detuvo inesperadamente. Reinicia RsFont.
error-dir-missing = Esa carpeta no existe.
error-dir-not-directory = La ruta seleccionada no es una carpeta.
error-dir-overlap = Esa carpeta se solapa con una carpeta que RsFont ya analiza.
error-generic = Error: { $message }
