# LinuxFrame no CyberGen

Estudo de 2026-12-04: como colocar o LinuxFrame no site do CyberGen (cybergen.mnstech.com.br).

## Como o CyberGen é hoje

- O CyberGen ainda gira em torno de um jogo só, o ROB RUN. A página inicial diz "Um jogo, bem feito", e o botão "sugerir um jogo" só mostra um aviso.
- Ele tem três partes. O site (React e Vite) tem wiki, mapa e guildas. A API (Fastify com Postgres) roda numa VPS com Docker e Caddy. O app de desktop (Tauri) lê a tela do jogo.
- Não existe catálogo de extensões no código. Não há tabela de "produto" ou "extensão", nem página de detalhe por extensão.
- O único item com versão e download é o próprio app do CyberGen:
  - `src/data/app.ts` lista os arquivos, e o manifesto fica em `/downloads/manifesto.json`.
  - A página de download é `/baixar`.
  - O app se atualiza sozinho pelo updater do Tauri.
- Login é pelo Discord. Pagamento existe só como tela, escondida enquanto `BETA = true`.

Para virar "hub de extensões para jogos", o CyberGen precisa de um catálogo, e esse catálogo ainda não existe.

## Como o LinuxFrame é

- App nativo em Rust (egui), só para Linux. Sai como RPM nas releases do GitHub (mnstechbr/LinuxFrame).
- Roda tudo na máquina do jogador. Não tem servidor nem conta própria, e nada fica rodando com o app fechado.
- A única conta externa que ele usa é a do warframe.market, que é opcional.

O LinuxFrame e o app do CyberGen não devem virar um app só. São tecnologias diferentes e jogos diferentes. O encaixe certo é o site.

## Três jeitos de encaixar

### A. Vitrine (pequeno, dá para fazer já)

O site ganha uma seção "Jogos" e uma página `/warframe`, que funciona como a página do LinuxFrame. Ela teria:

- Nome, para que serve e o que faz: inventário, farm, mercado, ajuda na tela de recompensas e combos.
- 4 a 6 capturas reais do app. O próprio app gera essas capturas com `--preview`.
- Um botão de download que aponta para a release mais recente no GitHub, com o comando `dnf` para instalar.
- O aviso de que é uma ferramenta de fã, sem ligação com a Digital Extremes.

O site do CyberGen não precisa de servidor novo nem de mudança no banco. A página inicial troca o texto "Um jogo" por algo como "Ferramentas para os seus jogos" e mostra dois cartões: ROB RUN e Warframe.

### B. Catálogo de verdade (médio)

É a vitrine feita do jeito que aguenta crescer:

- Um arquivo de dados, `src/data/extensoes.ts`, com uma entrada por extensão. Os campos são `slug`, `jogo`, `nome`, `resumo`, `plataformas`, `capturas`, `fonte da versão` e `downloads`.
- A página inicial e a `/baixar/:extensao` são montadas a partir desse arquivo. O ROB RUN passa a ser só a primeira entrada.
- O site lê a versão e os arquivos do LinuxFrame direto da API pública de releases do GitHub. Também daria para usar um `manifesto.json` gerado no fluxo de release do LinuxFrame, no mesmo formato do app do CyberGen.
- Com isso, cada nova extensão é uma entrada no arquivo, sem página nova.

Por enquanto basta um arquivo. Só vale passar para o banco quando houver muitas extensões ou alguém de fora publicando.

### C. Integração de conta (grande, depois)

- Entrar no CyberGen pelo Discord e ver no site o inventário e o progresso do Warframe, como as guildas do ROB RUN.
- Isso vai contra a regra do LinuxFrame de ficar tudo local. O app teria de enviar o inventário para a API. Isso exige escolha do jogador, servidor, LGPD e custo de VPS.
- Só faz sentido se houver uma função que precise de servidor, como um grupo de farm ou alerta para o clã.

## Recomendação

1. Fazer o **B começando pequeno**: o arquivo `extensoes.ts` com duas entradas (ROB RUN e Warframe) e a página `/warframe`. O custo fica perto do A, e o site já nasce pronto para mais extensões.
2. No LinuxFrame, o fluxo de release continua igual. O site lê a última release do GitHub, sem passo novo.
3. Deixar o C para quando houver uma função que precise dele.

## Cuidados

- **Marca:** usar "LinuxFrame para Warframe" e a arte do próprio app. Não usar o logo do Warframe. Mostrar o aviso de ferramenta não oficial.
- **Plataforma:** o LinuxFrame só funciona em Linux, e a página precisa deixar isso claro logo no topo. O app do CyberGen também tem versão para Windows.
- **Pagamento:** o LinuxFrame é gratuito. Se o plano pago do CyberGen um dia cobrir o LinuxFrame, isso é uma decisão de produto à parte.

## Decisão que falta

O CyberGen vai deixar de ser "um jogo" e virar hub de vários jogos? A recomendação acima só faz sentido se a resposta for sim. Isso muda o texto da página inicial, que hoje promete foco em um jogo só.
