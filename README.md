# Quick Open

Widget para Windows, escrito em Rust, que fica sempre por cima das outras janelas e abre até 20 pastas no VS Code com um clique: 5 no arco e as demais num menu.

O widget é um círculo azul pequeno. Ao clicar nele, as pastas aparecem como bolinhas em arco ao lado, e cada bolinha abre a sua pasta numa janela nova do VS Code (ou na janela que já está aberta, se você preferir).

## Download

Baixe o `.exe` da versão mais recente em [Releases](https://github.com/Posselinha/quick-open/releases/latest). Não precisa instalar: é só executar.

Como o executável não tem assinatura digital, o Windows SmartScreen pode avisar na primeira vez. Clique em "Mais informações" e depois em "Executar assim mesmo".

## Uso

| Ação | Como |
|---|---|
| Abrir ou fechar o arco de pastas | Clique no círculo azul |
| Mover o widget | Arraste o círculo azul |
| Abrir uma pasta no VS Code | Clique na bolinha dela; o nome aparece ao passar o mouse |
| Abrir a pasta no Explorer | **Shift**+clique na bolinha (ou no item do menu **…**). Num workspace, abre a pasta dele com o arquivo selecionado |
| Abrir um terminal na pasta | **Ctrl**+clique: o Windows Terminal, se estiver instalado, ou o PowerShell. Num workspace, abre na pasta onde está o arquivo |
| Adicionar pasta | Clique na bolinha **+**, que aparece enquanto houver menos de 20 pastas, ou arraste a pasta do Explorer até o widget |
| Adicionar workspace do VS Code | Botão direito no **+** → **Adicionar workspace (.code-workspace)…**, ou arraste o arquivo `.code-workspace` do Explorer até o widget |
| Ver as pastas além da 5ª | Com mais de 5 pastas, a 5ª posição do arco vira **…**: clique para abrir uma delas ou remover pelo submenu **Remover** |
| Remover pasta | Passe o mouse na bolinha e clique no **×** |
| Mudar a ordem das pastas | Arraste a bolinha para outra posição do arco (Esc cancela) |
| Abrir ou fechar o arco pelo teclado | **Ctrl+Alt+Shift+Q**, de qualquer programa |
| Abrir uma pasta pelo teclado | **Ctrl+Alt+Shift+1** a **9**, na ordem do config (o menu do **…** mostra o atalho de cada uma) |
| Abrir na janela do VS Code que já está aberta, em vez de uma nova | Botão direito no círculo azul → marque **Reusar a janela do VS Code** |
| Esconder ou mostrar o widget | Clique no ícone do Quick Open na bandeja (ao lado do relógio) |
| Menu (Esconder o widget, Reusar a janela do VS Code, Iniciar com o Windows, Abrir config.json, Sair) | Botão direito no círculo azul ou no ícone da bandeja |

O arco também fecha sozinho quando você clica fora dele.

Com o widget escondido, os atalhos continuam valendo: **Ctrl+Alt+Shift+Q** mostra o arco, que some de novo ao fechar. O widget continua escondido ao reiniciar, até você clicar no ícone da bandeja. Se o ícone não aparecer ao lado do relógio, ele está na seta **^** de ícones ocultos.

Se uma pasta não existir mais, ou se o VS Code não abrir, a bolinha dela fica com o contorno vermelho e o motivo aparece ao passar o mouse.

## Requisitos

- Windows 10 ou 11
- [Rust](https://rustup.rs) para compilar
- VS Code, com o comando `code` no PATH ou instalado no local padrão (`%LOCALAPPDATA%\Programs\Microsoft VS Code`)

## Compilar e rodar

```powershell
cargo build --release
.\target\release\quick-open.exe
```

A versão release roda sem janela de console. Só uma cópia do widget roda por vez: se você abrir outra, ela fecha sozinha.

## Iniciar com o Windows

1. Copie o executável para um lugar fixo. Assim, recompilar o projeto não esbarra no `.exe` em uso. Feche o widget antes.

   ```powershell
   New-Item -ItemType Directory -Force "$env:LOCALAPPDATA\Programs\quick-open"
   Copy-Item ".\target\release\quick-open.exe" "$env:LOCALAPPDATA\Programs\quick-open\" -Force
   ```

2. Abra essa cópia, clique com o botão direito no círculo azul e marque **Iniciar com o Windows**. O widget passa a abrir no login a partir do executável que estava rodando quando você marcou.

Para desativar, desmarque a mesma opção. Ela grava o valor `Quick Open` em `HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Run`. Um atalho `Quick Open.lnk` antigo na pasta `shell:startup` também conta como ligado e é removido ao desmarcar.

Depois de recompilar, repita o passo 1 para atualizar a cópia instalada.

## Configuração

As pastas e a posição do ícone ficam em `%APPDATA%\quick-open\config\config.json`:

```json
{
  "folders": [
    "C:\\projetos\\meu-app",
    { "path": "C:\\projetos\\outro", "color": "#e8a33d", "icon": "★" }
  ],
  "reuse_window": false,
  "pos_px": [291, 279]
}
```

Cada item pode ser uma pasta ou um arquivo `.code-workspace` (o rótulo mostra "(workspace)"), e pode ser só o caminho ou um objeto com campos opcionais:
- `color`: cor do contorno da bolinha, em `#RRGGBB` ou `#RGB`. Uma cor inválida é ignorada.
- `icon`: até 2 caracteres no lugar das iniciais, como `★`, `API` ou um emoji. O emoji aparece em uma cor só, e um caractere que nenhuma fonte do Windows tenha é trocado pelas iniciais.

`hidden`: aparece com `true` quando o widget foi escondido pela bandeja.

`reuse_window`: com `true`, a pasta abre na última janela ativa do VS Code (`code -r`) em vez de uma janela nova (`code -n`). É o mesmo que marcar **Reusar a janela do VS Code** no menu.

O próprio arquivo traz esse resumo, com um exemplo e sugestões de cores e símbolos, na chave `_ajuda` do topo. JSON não aceita comentários, então a ajuda é uma chave comum: o programa a regrava e a ignora na leitura.

Para editar, use **Abrir config.json** no menu do botão direito. O widget lê o arquivo de novo quando você abre o arco, usa um atalho ou move o ícone, então não precisa reiniciar.

`pos_px` é o canto do ícone em pixels da tela, o que vale também com vários monitores em escalas diferentes. Se a posição ficar fora da tela (por exemplo, depois de desconectar um monitor), o ícone volta sozinho para a borda mais próxima. Se o arquivo não existir, o widget começa vazio. Se tiver um erro de JSON, o widget avisa, guarda uma cópia em `config.json.bak` e segue com as pastas que já tinha (ou vazio, se acabou de abrir).

## Como funciona

O widget não usa framework de interface. Ele desenha tudo em software e entrega a imagem a uma janela *layered* do Windows (`UpdateLayeredWindow`) com transparência por pixel. Isso dá três coisas: bordas suavizadas nos círculos, cliques que passam pelas áreas transparentes e um executável de cerca de 3 MB.

| Arquivo | Responsabilidade |
|---|---|
| `src/main.rs` | Entrada: garante uma cópia só, carrega a configuração e abre a janela |
| `src/window.rs` | Janela Win32, mouse, arrasto, foco, DPI e o seletor de pasta numa thread separada |
| `src/app.rs` | Estado, geometria do arco, teste de clique e o que desenhar |
| `src/render.rs` | Desenho: círculos e linhas com `tiny-skia`, texto com `ab_glyph` e a fonte Segoe UI |
| `src/config.rs` | Leitura e gravação do `config.json` |
| `src/tray.rs` | Ícone na bandeja do sistema |
| `src/launcher.rs` | Executa `code -n <pasta>` (ou `-r`, para reusar a janela) sem abrir console |

## Publicar uma versão

O workflow [`.github/workflows/release.yml`](.github/workflows/release.yml) compila no Windows do GitHub e cria a release com o `.exe` sempre que uma tag `v*` é enviada:

```powershell
# 1. Suba o "version" no Cargo.toml (ex.: 0.2.0), compile e faça o commit
# 2. Crie e envie a tag
git tag v0.2.0
git push origin main v0.2.0
```

A tag precisa bater com a versão do `Cargo.toml`; se não bater, o workflow falha antes de publicar. As notas da release são geradas a partir dos commits.
