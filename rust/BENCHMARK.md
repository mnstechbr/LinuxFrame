# Python e Rust no LinuxFrame

**Decisão proposta** — usar Rust no aplicativo e manter Python como referência de paridade enquanto ampliamos os testes de captura.

## Ambiente e método

Medições feitas em 28 de novembro de 2026 no mesmo computador, com Intel Core i7-11800H, Fedora x86-64 e Warframe rodando no Steam/Proton. As versões foram Python 3.15.2 e Rust 1.100.0 compilado em modo `release`.

O comparador processou dois arquivos reais do mesmo inventário. O caso igual comparou o snapshot integral consigo próprio, com 4.469 pares de categoria e ID em cada arquivo. O caso diferente comparou esse snapshot com a captura anterior de 4.198 pares. Nas medições repetidas, as versões alternaram a ordem de execução depois de três rodadas de aquecimento. Os tempos incluem inicialização do processo e leitura dos arquivos ou da fila.

## Processamento dos arquivos e localização da fila

| Operação | Repetições por versão | Python mediana | Rust mediana | Python p95 | Rust p95 |
| --- | ---: | ---: | ---: | ---: | ---: |
| Comparar dois inventários iguais | 40 | 52,36 ms | 17,47 ms | 60,95 ms | 20,64 ms |
| Comparar inventários com diferenças | 40 | 51,78 ms | 16,40 ms | 62,69 ms | 18,78 ms |
| Localizar a fila de sincronização no jogo aberto | 25 | 208,02 ms | 28,95 ms | 237,43 ms | 32,22 ms |

Os relatórios dos comparadores coincidiram. O caso igual encontrou zero diferenças. O caso diferente encontrou 271. Os dois coletores localizaram duas filas no Warframe aberto.

## Monitoramento no Proton

Os dois coletores rodaram ao mesmo tempo. A janela ociosa foi de 15 segundos. A janela completa durou cerca de 57 segundos e incluiu a ida ao Relay e o retorno ao Orbitador.

| Medida | Python | Rust |
| --- | ---: | ---: |
| CPU na janela ociosa em relação a um núcleo | 3,02% | 0,91% |
| RAM residente ao fim da janela ociosa | 21,66 MiB | 3,83 MiB |
| CPU acumulada na sessão de teste | 4.782 ms | 3.559 ms |
| Pico de RAM durante a sessão de teste | 36,59 MiB | 22,57 MiB |
| Sincronizações observadas | 2 | 2 |

As duas versões exportaram o mesmo conteúdo nas duas sincronizações. Cada documento tinha 4.542 registros de inventário em 42 categorias. O Rust terminou de gravar o arquivo e anunciar o resultado 52,03 ms antes no primeiro evento e 50,44 ms antes no segundo. Essa diferença foi observada pelo coletor das medições no mesmo computador.

Durante as duas transições, o inventário ficou estável. Os testes de contrato cobrem ganhos, reduções, categorias sem quantidade confiável e comparação entre os formatos de exportação. A medição ao vivo teve duas sincronizações e precisa de mais amostras para estimar a taxa de captura em missões longas.

## Como repetir

No diretório `rust` do projeto:

```bash
cargo build --release --locked
cargo test --release --locked
python3 benchmarks/benchmark.py probe --rounds 25 --output probe.json
python3 benchmarks/benchmark.py live --idle-seconds 15 --output live.json
```

O modo `live` imprime `CAPTURA_PRONTA` após medir o jogo em repouso. A partir daí, faça uma transição que sincronize o inventário. Para a comparação em disco, use o modo `compare` com `--snapshot` para o inventário integral e `--reference` para a exportação anterior.

As medições detalhadas, incluindo CPU e RAM das rodadas repetidas, estão em `benchmarks/resultados.json`.
