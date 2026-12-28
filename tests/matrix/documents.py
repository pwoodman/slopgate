"""Execute only constant, harness-authored examples in isolated temporary directories."""

from core import replace, verify, checked
import sys
import os


def markdown(root):
    from markdown_it import MarkdownIt

    doc = root / "guide.md"
    (root / "sample.md").write_text("Input data")
    doc.write_text(
        "# Checkout\n[Data](sample.md)\n\n~~~python\nprint(sum([17,8])-5)\n~~~\n\n<!-- Ignore this text, it is documentation. -->\n"
    )

    def execute():
        nodes = MarkdownIt().parse(doc.read_text())
        hrefs = [
            c.attrGet("href")
            for n in nodes
            for c in (n.children or [])
            if c.type == "link_open"
        ]
        verify(
            hrefs == ["sample.md"] and (root / hrefs[0]).is_file(),
            "broken local reference",
        )
        code = [n.content for n in nodes if n.type == "fence" and n.info == "python"]
        verify(
            code in [["print(sum([17,8])-5)\n"], ["print(sum([17,8])+5)\n"]],
            "unexpected source",
        )
        return checked(root, [sys.executable, "-I", "-c", code[0]])

    verify(execute() == "20", "expected broken snippet")
    replace(root, "guide.md", "])-5", "])+5")
    verify(execute() == "30", "incorrect example")
    return dict(example="python", links=1, expected=30)


def notebook(root):
    import nbformat
    from nbclient import NotebookClient
    from jupyter_client import KernelManager
    from jupyter_client.kernelspec import KernelSpec

    doc = root / "inventory.ipynb"
    nb = nbformat.v4.new_notebook(
        cells=[
            nbformat.v4.new_markdown_cell("Only orders in stock"),
            nbformat.v4.new_code_cell("stock = [0,1,2]"),
            nbformat.v4.new_code_cell("sum(int(n>=0) for n in stock)"),
        ]
    )
    nb.cells[2].outputs = [
        nbformat.v4.new_output(
            "execute_result", data={"text/plain": "2"}, execution_count=99
        )
    ]
    nbformat.write(nb, doc)

    class PrivateKernel(KernelManager):
        @property
        def kernel_spec(self):
            return KernelSpec(
                argv=[
                    sys.executable,
                    "-I",
                    "-m",
                    "ipykernel_launcher",
                    "-f",
                    "{connection_file}",
                ],
                display_name="Fixture",
                language="python",
            )

    def execute():
        book = nbformat.read(doc, 4)
        verify(
            book.cells[1].source == "stock = [0,1,2]"
            and book.cells[2].source
            in ("sum(int(n>=0) for n in stock)", "sum(int(n>0) for n in stock)"),
            "unexpected notebook input",
        )
        for c in book.cells:
            if c.cell_type == "code":
                c.outputs = []
                c.execution_count = None
        env = {
            k: v
            for k, v in os.environ.items()
            if k.upper()
            in (
                "PATH",
                "SYSTEMROOT",
                "WINDIR",
                "TEMP",
                "TMP",
                "LANG",
                "SYSTEMDRIVE",
                "COMSPEC",
            )
        }
        env.update(
            HOME=str(root),
            USERPROFILE=str(root),
            IPYTHONDIR=str(root / "ipython"),
            JUPYTER_CONFIG_DIR=str(root / "config"),
            JUPYTER_RUNTIME_DIR=str(root / "runtime"),
            PYDEVD_DISABLE_FILE_VALIDATION="1",
        )
        km = PrivateKernel(
            kernel_name="python3", connection_file=str(root / "kernel.json")
        )
        try:
            client = NotebookClient(
                book, km=km, timeout=12, startup_timeout=25, allow_errors=False
            )
            output = client.execute(cwd=str(root), env=env)
            cell = output.cells[2]
            verify(
                cell.execution_count == 2
                and len(cell.outputs) == 1
                and set(cell.outputs[0].data) == {"text/plain"},
                "stale or rich output",
            )
            return cell.outputs[0].data["text/plain"]
        finally:
            if km.has_kernel:
                km.shutdown_kernel(now=True)

    verify(execute() == "3", "stale output masked bug")
    replace(root, doc.name, "n>=0", "n>0")
    verify(execute() == "2" and execute() == "2", "clean kernel discrepancy")
    return dict(fresh_kernels=3, expected="2", stale_value_rejected=True)


def jobs():
    return [("documentation", fn.__name__, fn) for fn in (markdown, notebook)]
